//! Ton-Ausgabe für SynqX: PCM (s16, Stereo, 44,1 kHz) über WASAPI (Windows) bzw. cpal (Linux).
//!
//! Eigener Thread, anpassender Puffer: klein bei gutem WLAN, größer wenn der Ton abreißt.
//! Läuft zu viel Ton auf, wird das Älteste verworfen, damit der Ton nie hinter dem Bild herläuft.
//! Lautstärke als 0..1 (wird mit einer Hörkurve angewendet), stumm = 0.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

const RATE: usize = 44_100;

#[derive(Clone)]
pub struct Player {
    tx: Sender<Cmd>,
    gain: Arc<AtomicU32>,
}

enum Cmd {
    Pcm(Vec<i16>),
    Flush,
}

impl Player {
    /// Startet den Ton-Thread. Fehlt ein Ausgabegerät, wird der Ton verworfen
    /// und später erneut versucht.
    pub fn start() -> Self {
        let (tx, rx) = channel();
        let gain = Arc::new(AtomicU32::new(1.0f32.to_bits()));
        let g = gain.clone();
        std::thread::Builder::new()
            .name("ton".into())
            .spawn(move || run(rx, g))
            .expect("Ton-Thread");
        Self { tx, gain }
    }

    /// Lautstärke 0..1 (linear auf dem Regler, intern mit Hörkurve).
    pub fn set_volume(&self, v: f32) {
        let v = v.clamp(0.0, 1.0);
        // -40 dB .. 0 dB, 0 = stumm
        let g = if v <= 0.0 { 0.0 } else { 10f32.powf((v - 1.0) * 40.0 / 20.0) };
        self.gain.store(g.to_bits(), Ordering::Relaxed);
    }

    pub fn push(&self, samples: Vec<i16>) {
        let _ = self.tx.send(Cmd::Pcm(samples));
    }

    pub fn flush(&self) {
        let _ = self.tx.send(Cmd::Flush);
    }
}

/// Linux: Ausgabe über cpal (ALSA/PulseAudio/PipeWire).
/// Gleiche Pufferlogik wie unter Windows: anfangs 40 ms sammeln, bei Aussetzern bis 300 ms,
/// nach 20 s ohne Aussetzer langsam zurück. Zu viel Aufgelaufenes wird verworfen.
#[cfg(not(windows))]
fn run(rx: Receiver<Cmd>, gain: Arc<AtomicU32>) {
    use std::sync::Mutex;
    let shared = Arc::new(Mutex::new(unix::Queue::new()));
    let mut quick = 0u32;
    loop {
        let Some(out) = unix::open(shared.clone(), gain.clone()) else {
            // kein Gerät: Ton verwerfen, in 1 s erneut versuchen
            if !idle(&rx, Duration::from_secs(1)) {
                return;
            }
            if let Ok(mut q) = shared.lock() {
                q.clear();
            }
            continue;
        };
        let opened = std::time::Instant::now();
        loop {
            let cmd = match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            let mut q = shared.lock().unwrap_or_else(|e| e.into_inner());
            match cmd {
                Some(Cmd::Pcm(s)) => q.push(&s),
                Some(Cmd::Flush) => q.clear(),
                None => {}
            }
            while let Ok(c) = rx.try_recv() {
                match c {
                    Cmd::Pcm(s) => q.push(&s),
                    Cmd::Flush => q.clear(),
                }
            }
            if q.failed {
                // Gerät weg (z. B. Kopfhörer abgesteckt): neu öffnen
                q.failed = false;
                break;
            }
        }
        drop(out);
        // Gerät fällt gleich nach dem Öffnen wieder aus: nicht ständig neu öffnen
        let wait = reopen_wait(&mut quick, opened.elapsed());
        if !wait.is_zero() && !idle(&rx, wait) {
            return;
        }
    }
}

/// Wartet (Ton wird verworfen). Gibt false zurück, wenn die App beendet wurde.
fn idle(rx: &Receiver<Cmd>, wait: Duration) -> bool {
    let deadline = std::time::Instant::now() + wait;
    while std::time::Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return false,
        }
    }
    true
}

/// Pause vor dem erneuten Öffnen: lief das Gerät nur kurz (unter 2 s), wächst sie (0,5 s, 1 s … höchstens 5 s),
/// sonst sofort neu öffnen (normaler Gerätewechsel). `quick` zählt kurze Läufe in Folge.
fn reopen_wait(quick: &mut u32, ran: Duration) -> Duration {
    if ran >= Duration::from_secs(2) {
        *quick = 0;
        return Duration::ZERO;
    }
    *quick = quick.saturating_add(1);
    Duration::from_millis(500u64.saturating_mul(*quick as u64).min(5000))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neu_oeffnen_ohne_dauerschleife() {
        let mut q = 0;
        // normaler Wechsel (Kopfhörer eingesteckt): sofort
        assert_eq!(reopen_wait(&mut q, Duration::from_secs(30)), Duration::ZERO);
        // fällt immer gleich wieder aus: wachsende Pause, höchstens 5 s
        let w: Vec<u64> = (0..12).map(|_| reopen_wait(&mut q, Duration::from_millis(10)).as_millis() as u64).collect();
        assert_eq!(&w[..3], &[500, 1000, 1500]);
        assert_eq!(*w.last().unwrap(), 5000);
        // läuft wieder stabil: zurückgesetzt
        assert_eq!(reopen_wait(&mut q, Duration::from_secs(3)), Duration::ZERO);
        assert_eq!(reopen_wait(&mut q, Duration::ZERO).as_millis(), 500);
    }
}

#[cfg(not(windows))]
mod unix {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::Mutex;

    const MS: usize = RATE / 1000 * 2; // Werte pro Millisekunde (Stereo)
    const BASE: usize = 40 * MS;
    const MAX: usize = 300 * MS;

    pub struct Queue {
        data: VecDeque<i16>,
        target: usize,
        playing: bool,
        calm: std::time::Instant,
        pub failed: bool,
    }

    impl Queue {
        pub fn new() -> Self {
            Self { data: VecDeque::with_capacity(RATE), target: BASE, playing: false, calm: std::time::Instant::now(), failed: false }
        }

        pub fn clear(&mut self) {
            self.data.clear();
            self.playing = false;
            self.target = BASE;
        }

        pub fn push(&mut self, s: &[i16]) {
            self.data.extend(s.iter().copied());
            // viel zu viel aufgelaufen: auf den Zielwert kürzen, damit der Ton nicht hinter dem Bild herläuft
            if self.data.len() > self.target + 150 * MS {
                let n = self.data.len() - self.target;
                self.data.drain(..n - n % 2);
            }
        }

        /// Gerätepuffer füllen: `out` hat `channels` Kanäle, Quelle ist immer Stereo
        pub fn fill(&mut self, out: &mut [f32], channels: usize, gain: f32) {
            let frames = out.len() / channels.max(1);
            if !self.playing && self.data.len() >= self.target {
                self.playing = true;
            }
            let mut i = 0;
            if self.playing {
                while i < frames && self.data.len() >= 2 {
                    let l = self.data.pop_front().unwrap_or(0) as f32 / 32768.0 * gain;
                    let r = self.data.pop_front().unwrap_or(0) as f32 / 32768.0 * gain;
                    let o = &mut out[i * channels..(i + 1) * channels];
                    match channels {
                        1 => o[0] = (l + r) * 0.5,
                        _ => {
                            o[0] = l;
                            o[1] = r;
                            for x in o.iter_mut().skip(2) {
                                *x = 0.0;
                            }
                        }
                    }
                    i += 1;
                }
                if i < frames {
                    // Aussetzer: Puffer vergrößern und neu sammeln
                    self.playing = false;
                    self.target = (self.target + 40 * MS).min(MAX);
                    self.calm = std::time::Instant::now();
                } else if self.target > BASE && self.calm.elapsed() > Duration::from_secs(20) {
                    self.target -= 10 * MS;
                    self.calm = std::time::Instant::now();
                }
            }
            for x in out[i * channels..].iter_mut() {
                *x = 0.0;
            }
        }
    }

    /// Standard-Ausgabegerät mit 44,1 kHz öffnen (sonst mit dessen Rate, dann wird umgerechnet)
    pub fn open(q: Arc<Mutex<Queue>>, gain: Arc<AtomicU32>) -> Option<cpal::Stream> {
        let host = cpal::default_host();
        let dev = host.default_output_device()?;
        let def = dev.default_output_config().ok()?;
        let channels = def.channels().max(1);
        // 44,1 kHz, wenn das Gerät es kann; sonst die Geräterate mit einfacher Umrechnung
        let can_44 = dev
            .supported_output_configs()
            .ok()?
            .any(|c| c.channels() == channels && c.min_sample_rate() <= RATE as u32 && c.max_sample_rate() >= RATE as u32);
        let rate = if can_44 { RATE as u32 } else { def.sample_rate() };
        let config = cpal::StreamConfig { channels, sample_rate: rate, buffer_size: cpal::BufferSize::Default };
        let q2 = q.clone();
        let step = RATE as f64 / rate as f64;
        let mut tmp: Vec<f32> = Vec::new();
        let mut pos = 0.0f64;
        let stream = dev
            .build_output_stream(
                config,
                move |out: &mut [f32], _| {
                    let g = f32::from_bits(gain.load(Ordering::Relaxed));
                    let ch = channels as usize;
                    let mut q = q.lock().unwrap_or_else(|e| e.into_inner());
                    if (step - 1.0).abs() < 1e-9 {
                        q.fill(out, ch, g);
                        return;
                    }
                    // andere Geräterate: lineare Umrechnung aus einem Zwischenpuffer (Stereo, 44,1 kHz)
                    let frames = out.len() / ch;
                    let need = ((frames as f64) * step).ceil() as usize + 2;
                    tmp.resize(need * 2, 0.0);
                    q.fill(&mut tmp, 2, g);
                    for f in 0..frames {
                        let x = pos + f as f64 * step;
                        let i = x as usize;
                        let t = (x - i as f64) as f32;
                        let j = (i + 1).min(need - 1);
                        let l = tmp[i * 2] * (1.0 - t) + tmp[j * 2] * t;
                        let r = tmp[i * 2 + 1] * (1.0 - t) + tmp[j * 2 + 1] * t;
                        let o = &mut out[f * ch..(f + 1) * ch];
                        if ch == 1 {
                            o[0] = (l + r) * 0.5;
                        } else {
                            o[0] = l;
                            o[1] = r;
                        }
                    }
                    pos = 0.0;
                },
                move |_e| {
                    if let Ok(mut q) = q2.lock() {
                        q.failed = true;
                    }
                },
                None,
            )
            .ok()?;
        stream.play().ok()?;
        Some(stream)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn puffer_sammelt_erst_und_spielt_dann() {
            let mut q = Queue::new();
            let mut out = vec![1.0f32; 64];
            q.push(&[1000; 100]);
            q.fill(&mut out, 2, 1.0);
            assert!(out.iter().all(|x| *x == 0.0), "unter 40 ms: Stille");
            q.push(&vec![16384; BASE]);
            q.fill(&mut out, 2, 1.0);
            assert!(out.iter().all(|x| *x > 0.0));
            // Aussetzer vergrößert den Puffer
            q.clear();
            q.push(&vec![16384; BASE]);
            let mut big = vec![0.0f32; BASE * 2];
            q.fill(&mut big, 2, 1.0);
            assert!(q.target > BASE);
            // zu viel aufgelaufen: wird gekürzt
            q.clear();
            q.push(&vec![1; BASE + 200 * MS]);
            assert!(q.data.len() <= BASE + 150 * MS + 2 * MS);
        }
    }
}

#[cfg(windows)]
fn run(rx: Receiver<Cmd>, gain: Arc<AtomicU32>) {
    use windows::Win32::System::Com::*;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut queue: VecDeque<i16> = VecDeque::with_capacity(RATE);
    let mut quick = 0u32;
    loop {
        match wasapi::Out::open() {
            Ok(out) => {
                let opened = std::time::Instant::now();
                if !pump(&out, &rx, &gain, &mut queue) {
                    return; // App beendet
                }
                // Gerät weg (z. B. Kopfhörer abgesteckt, AUDCLNT_E_DEVICE_INVALIDATED) oder anderes
                // Standardgerät: neu öffnen. Fällt es gleich wieder aus, erst kurz warten (keine Dauerschleife).
                drop(out);
                let wait = reopen_wait(&mut quick, opened.elapsed());
                if !wait.is_zero() {
                    if !idle(&rx, wait) {
                        return;
                    }
                    queue.clear();
                }
            }
            Err(_) => {
                // kein Gerät: Ton verwerfen, in 1 s erneut versuchen
                if !idle(&rx, Duration::from_secs(1)) {
                    return;
                }
                queue.clear();
            }
        }
    }
}

/// Gibt false zurück, wenn die App beendet wurde.
///
/// Anpassender Puffer: Bei gutem WLAN bleibt er klein (geringe Verzögerung). Reißt der Ton ab,
/// weil Pakete stoßweise kommen, wird er größer (bis 300 ms) und erst wieder abgespielt, wenn
/// genug da ist – statt ständig zu knacken. Nach 20 s ohne Aussetzer schrumpft er langsam zurück.
#[cfg(windows)]
fn pump(out: &wasapi::Out, rx: &Receiver<Cmd>, gain: &AtomicU32, queue: &mut VecDeque<i16>) -> bool {
    const MS: usize = RATE / 1000 * 2; // Werte pro Millisekunde (Stereo)
    const BASE: usize = 40 * MS;
    const MAX: usize = 300 * MS;
    let mut target = BASE;
    let mut playing = false;
    let mut calm = std::time::Instant::now();
    let mut checked = std::time::Instant::now();
    loop {
        // Standard-Ausgabegerät gewechselt (z. B. Kopfhörer eingesteckt)? Dann dorthin wechseln.
        if checked.elapsed() > Duration::from_secs(1) {
            checked = std::time::Instant::now();
            if wasapi::default_id().is_some_and(|id| id != out.id) {
                return true;
            }
        }
        let mut flushed = false;
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok(Cmd::Pcm(s)) => queue.extend(s),
            Ok(Cmd::Flush) => flushed = true,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return false,
        }
        while let Ok(c) = rx.try_recv() {
            match c {
                Cmd::Pcm(s) => queue.extend(s),
                Cmd::Flush => {
                    queue.clear();
                    flushed = true;
                }
            }
        }
        if flushed {
            queue.clear();
            playing = false;
            target = BASE;
        }
        // Viel zu viel aufgelaufen (z. B. nach einem Stau): auf den Zielwert kürzen,
        // damit der Ton nicht hinter dem Bild herläuft
        if queue.len() > target + 150 * MS {
            let n = queue.len() - target;
            queue.drain(..n - n % 2);
        }
        if !playing {
            if queue.len() < target {
                continue; // erst genug sammeln, dann gleichmäßig abspielen
            }
            playing = true;
        }
        let g = f32::from_bits(gain.load(Ordering::Relaxed));
        let left = match out.write(queue, g) {
            Ok(l) => l,
            Err(_) => return true,
        };
        if queue.is_empty() && left < 5 {
            // Aussetzer: Puffer vergrößern und neu sammeln
            playing = false;
            target = (target + 40 * MS).min(MAX);
            calm = std::time::Instant::now();
        } else if target > BASE && calm.elapsed() > Duration::from_secs(20) {
            target -= 10 * MS;
            calm = std::time::Instant::now();
        }
    }
}

#[cfg(windows)]
mod wasapi {
    use super::*;
    use windows::core::*;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::*;

    /// Kennung des aktuellen Standard-Ausgabegeräts
    pub fn default_id() -> Option<String> {
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            let p = dev.GetId().ok()?;
            let id = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            id
        }
    }

    pub struct Out {
        pub id: String,
        client: IAudioClient,
        render: IAudioRenderClient,
        frames: u32,
    }

    impl Out {
        pub fn open() -> Result<Self> {
            unsafe {
                let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
                let id = {
                    let p = dev.GetId()?;
                    let id = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as *const _));
                    id
                };
                let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
                let fmt = WAVEFORMATEX {
                    wFormatTag: WAVE_FORMAT_PCM as u16,
                    nChannels: 2,
                    nSamplesPerSec: RATE as u32,
                    nAvgBytesPerSec: (RATE * 4) as u32,
                    nBlockAlign: 4,
                    wBitsPerSample: 16,
                    cbSize: 0,
                };
                client.Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    400_000, // 40 ms
                    0,
                    &fmt,
                    None,
                )?;
                let frames = client.GetBufferSize()?;
                let render: IAudioRenderClient = client.GetService()?;
                client.Start()?;
                Ok(Self { id, client, render, frames })
            }
        }

        /// Schreibt so viel wie Platz ist. Gibt zurück, wie viele Millisekunden danach noch im
        /// Gerätepuffer liegen (0 = gleich ist Stille).
        pub fn write(&self, queue: &mut VecDeque<i16>, gain: f32) -> Result<u32> {
            unsafe {
                let padding = self.client.GetCurrentPadding()?;
                let free = self.frames.saturating_sub(padding);
                let n = free.min((queue.len() / 2) as u32);
                let left_ms = (padding + n) * 1000 / RATE as u32;
                if n == 0 {
                    return Ok(left_ms);
                }
                let p = self.render.GetBuffer(n)? as *mut i16;
                let out = std::slice::from_raw_parts_mut(p, n as usize * 2);
                for (o, s) in out.iter_mut().zip(queue.drain(..n as usize * 2)) {
                    *o = (s as f32 * gain).clamp(-32768.0, 32767.0) as i16;
                }
                self.render.ReleaseBuffer(n, 0)?;
                Ok(left_ms)
            }
        }
    }

    impl Drop for Out {
        fn drop(&mut self) {
            unsafe {
                let _ = self.client.Stop();
            }
        }
    }
}
