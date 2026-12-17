//! Hardware-Video-Dekodierung für SynqX unter Windows.
//!
//! H.264 oder H.265 (Annex B) → Media-Foundation-Decoder auf der Grafikkarte (DXVA, Low-Latency)
//! → NV12-Textur → D3D11-Videoprozessor → BGRA-Textur, die Direct2D direkt anzeigen kann.
//! Kein Umweg über die CPU, keine Puffer: jedes fertige Bild steht sofort bereit.

use std::mem::ManuallyDrop;

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;

/// Fertiges Bild (BGRA, sichtbarer Bereich ohne Ausrichtungs-Ränder).
pub struct Frame {
    pub texture: ID3D11Texture2D,
    pub width: u32,
    pub height: u32,
}

struct Processor {
    in_w: u32,
    in_h: u32,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    out: ID3D11Texture2D,
    out_view: ID3D11VideoProcessorOutputView,
}

pub struct Decoder {
    device: ID3D11Device,
    video_device: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    mft: IMFTransform,
    _manager: IMFDXGIDeviceManager,
    hardware: bool,
    provides_samples: bool,
    out_size: u32,
    /// sichtbarer Bereich des dekodierten Bildes
    width: u32,
    height: u32,
    proc_: Option<Processor>,
    /// Ersatz bei Software-Dekodierung (Bild liegt im Speicher)
    upload: Option<(ID3D11Texture2D, u32, u32)>,
    time: i64,
    /// Farbbereich des Videos: true = 0–255 (iPhone-Spiegelung), false = 16–235
    full_range: bool,
    hevc: bool,
}

/// Sucht einen H.265-Decoder (HEVC-Erweiterung von Microsoft bzw. vom Hersteller).
unsafe fn find_hevc() -> Option<IMFActivate> {
    let input = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_HEVC };
    let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut n = 0u32;
    let flags = MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_LOCALMFT | MFT_ENUM_FLAG_SORTANDFILTER;
    MFTEnumEx(MFT_CATEGORY_VIDEO_DECODER, flags, Some(&input), None, &mut list, &mut n).ok()?;
    if list.is_null() {
        return None;
    }
    let all = std::slice::from_raw_parts_mut(list, n as usize);
    let first = all.first().cloned().flatten();
    for a in all.iter_mut() {
        *a = None; // Referenzen freigeben
    }
    CoTaskMemFree(Some(list as *const core::ffi::c_void));
    first
}

/// Ob auf diesem PC H.265 dekodiert werden kann
pub fn hevc_available() -> bool {
    unsafe { find_hevc().is_some() }
}

/// Einmal pro Prozess aufrufen.
pub fn startup() -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL)
    }
}

impl Decoder {
    /// `device` muss mit D3D11_CREATE_DEVICE_VIDEO_SUPPORT erzeugt sein.
    pub fn new_h264(device: &ID3D11Device) -> Result<Self> {
        Self::new(device, false, (0, 0))
    }

    /// Decoder für H.264 (`hevc` = false) oder H.265 (`hevc` = true).
    /// `size`: Bildgröße, falls schon bekannt. Der H.265-Decoder von Microsoft braucht sie
    /// beim Anlegen (sonst MF_E_ATTRIBUTENOTFOUND); spätere Größenwechsel erkennt er selbst.
    pub fn new(device: &ID3D11Device, hevc: bool, size: (u32, u32)) -> Result<Self> {
        unsafe {
            if let Ok(mt) = device.cast::<ID3D11Multithread>() {
                let _ = mt.SetMultithreadProtected(true);
            }
            let video_device: ID3D11VideoDevice = device.cast()?;
            let ctx = device.GetImmediateContext()?;
            let video_context: ID3D11VideoContext = ctx.cast()?;

            let mut token = 0u32;
            let mut manager = None;
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.unwrap();
            manager.ResetDevice(device, token)?;

            let mft: IMFTransform = if hevc {
                let Some(act) = find_hevc() else {
                    return Err(Error::new(MF_E_TOPO_CODEC_NOT_FOUND, airplay::lang::tr3("H.265-Decoder fehlt (HEVC-Videoerweiterung)", "H.265 decoder missing (HEVC Video Extensions)", "H.265 디코더가 없습니다 (HEVC 비디오 확장)")));
                };
                act.ActivateObject()?
            } else {
                CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)?
            };
            if let Ok(attr) = mft.GetAttributes() {
                let _ = attr.SetUINT32(&CODECAPI_AVLowLatencyMode, 1);
            }
            // Hardware-Beschleunigung einschalten (schlägt fehl → Software, funktioniert trotzdem)
            let hardware = mft
                .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)
                .is_ok();

            let input = MFCreateMediaType()?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input.SetGUID(&MF_MT_SUBTYPE, if hevc { &MFVideoFormat_HEVC } else { &MFVideoFormat_H264 })?;
            if hevc {
                let (w, h) = if size.0 > 0 && size.1 > 0 { size } else { (1920, 1080) };
                input.SetUINT64(&MF_MT_FRAME_SIZE, ((w as u64) << 32) | h as u64)?;
                input.SetUINT64(&MF_MT_FRAME_RATE, (60u64 << 32) | 1)?;
                input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            }
            mft.SetInputType(0, &input, 0)?;

            let mut dec = Self {
                device: device.clone(),
                video_device,
                video_context,
                mft,
                _manager: manager,
                hardware,
                provides_samples: hardware,
                out_size: 0,
                width: 0,
                height: 0,
                proc_: None,
                upload: None,
                time: 0,
                full_range: true,
                hevc,
            };
            dec.negotiate_output()?;
            dec.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            dec.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(dec)
        }
    }

    pub fn hardware(&self) -> bool {
        self.hardware
    }

    pub fn is_hevc(&self) -> bool {
        self.hevc
    }

    unsafe fn negotiate_output(&mut self) -> Result<()> {
        let mut i = 0;
        while let Ok(t) = self.mft.GetOutputAvailableType(0, i) {
            if t.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12 {
                self.mft.SetOutputType(0, &t, 0)?;
                break;
            }
            i += 1;
        }
        let cur = match self.mft.GetOutputCurrentType(0) {
            Ok(c) => c,
            Err(_) => return Ok(()), // vor dem ersten SPS noch kein Format
        };
        let size = cur.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0);
        let (mut w, mut h) = ((size >> 32) as u32, (size & 0xffff_ffff) as u32);
        let mut area = MFVideoArea::default();
        let mut got = 0u32;
        let blob = std::slice::from_raw_parts_mut(
            &mut area as *mut MFVideoArea as *mut u8,
            std::mem::size_of::<MFVideoArea>(),
        );
        if cur.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, blob, Some(&mut got)).is_ok()
            && area.Area.cx > 0
            && area.Area.cy > 0
        {
            w = area.Area.cx as u32;
            h = area.Area.cy as u32;
        }
        self.width = w;
        self.height = h;
        // Das iPhone sendet „Vollbereich“ (0–255, BT.709). Falsch eingestellt wirkt das Bild zu kontrastreich.
        self.full_range = match cur.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE) {
            Ok(v) => v != MFNominalRange_16_235.0 as u32,
            Err(_) => true,
        };
        let info = self.mft.GetOutputStreamInfo(0)?;
        self.out_size = info.cbSize;
        self.provides_samples = info.dwFlags
            & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32
            != 0;
        Ok(())
    }

    /// Eine Zugriffseinheit (ein Bild, Annex B) dekodieren.
    /// Gibt das neueste fertige Bild zurück (oder None, wenn noch keins fertig ist).
    pub fn decode(&mut self, data: &[u8]) -> Result<Option<Frame>> {
        unsafe {
            let buffer = MFCreateMemoryBuffer(data.len() as u32)?;
            let mut ptr = std::ptr::null_mut();
            buffer.Lock(&mut ptr, None, None)?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(data.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(self.time)?;
            sample.SetSampleDuration(166_666)?;
            self.time += 166_666;

            let mut frame = None;
            if let Err(e) = self.mft.ProcessInput(0, &sample, 0) {
                // Decoder voll: erst Ausgabe abholen, dann nochmal versuchen
                if e.code() == MF_E_NOTACCEPTING {
                    frame = self.drain()?;
                    self.mft.ProcessInput(0, &sample, 0)?;
                } else {
                    return Err(e);
                }
            }
            if let Some(f) = self.drain()? {
                frame = Some(f);
            }
            Ok(frame)
        }
    }

    unsafe fn drain(&mut self) -> Result<Option<Frame>> {
        let mut last = None;
        loop {
            let mut out = [MFT_OUTPUT_DATA_BUFFER::default()];
            if !self.provides_samples {
                let s = MFCreateSample()?;
                let b = MFCreateMemoryBuffer(self.out_size.max(1))?;
                s.AddBuffer(&b)?;
                out[0].pSample = ManuallyDrop::new(Some(s));
            }
            let mut status = 0u32;
            let r = self.mft.ProcessOutput(0, &mut out, &mut status);
            let sample = ManuallyDrop::take(&mut out[0].pSample);
            let _events = ManuallyDrop::take(&mut out[0].pEvents);
            match r {
                Ok(()) => {
                    if let Some(s) = sample {
                        if let Some(f) = self.convert(&s)? {
                            last = Some(f);
                        }
                    }
                }
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    // neue Größe (z. B. iPhone gedreht)
                    self.negotiate_output()?;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(last)
    }

    unsafe fn convert(&mut self, sample: &IMFSample) -> Result<Option<Frame>> {
        if self.width == 0 || self.height == 0 {
            return Ok(None);
        }
        let buffer = sample.GetBufferByIndex(0)?;
        let (tex, slice) = if let Ok(dxgi) = buffer.cast::<IMFDXGIBuffer>() {
            let mut raw = std::ptr::null_mut();
            dxgi.GetResource(&ID3D11Texture2D::IID, &mut raw)?;
            let tex = ID3D11Texture2D::from_raw(raw);
            (tex, dxgi.GetSubresourceIndex()?)
        } else {
            (self.upload_nv12(&buffer)?, 0)
        };

        let mut desc = D3D11_TEXTURE2D_DESC::default();
        tex.GetDesc(&mut desc);
        self.ensure_processor(desc.Width, desc.Height)?;
        let p = self.proc_.as_ref().unwrap();

        let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: slice },
            },
        };
        let mut in_view = None;
        self.video_device
            .CreateVideoProcessorInputView(&tex, &p.enumerator, &in_desc, Some(&mut in_view))?;

        let src = RECT { left: 0, top: 0, right: self.width as i32, bottom: self.height as i32 };
        self.video_context.VideoProcessorSetStreamSourceRect(&p.processor, 0, true, Some(&src));
        self.video_context.VideoProcessorSetStreamDestRect(&p.processor, 0, true, Some(&src));
        self.video_context.VideoProcessorSetOutputTargetRect(&p.processor, true, Some(&src));

        let mut stream = [D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: true.into(),
            pInputSurface: ManuallyDrop::new(in_view),
            ..Default::default()
        }];
        // Eingang: YCbCr BT.709; Bereich 0–255 (Bits 4–5 = 2) oder 16–235 (= 1)
        let range = if self.full_range { 2 } else { 1 };
        let input_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: (1 << 2) | (range << 4) };
        self.video_context.VideoProcessorSetStreamColorSpace(&p.processor, 0, &input_cs);
        let r = self.video_context.VideoProcessorBlt(&p.processor, &p.out_view, 0, &stream);
        ManuallyDrop::drop(&mut stream[0].pInputSurface);
        r?;
        Ok(Some(Frame { texture: p.out.clone(), width: self.width, height: self.height }))
    }

    unsafe fn ensure_processor(&mut self, in_w: u32, in_h: u32) -> Result<()> {
        if let Some(p) = &self.proc_ {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            p.out.GetDesc(&mut d);
            if p.in_w == in_w && p.in_h == in_h && d.Width == self.width && d.Height == self.height {
                return Ok(());
            }
        }
        let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 },
            InputWidth: in_w,
            InputHeight: in_h,
            OutputFrameRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 },
            OutputWidth: self.width,
            OutputHeight: self.height,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
        };
        let enumerator = self.video_device.CreateVideoProcessorEnumerator(&content)?;
        let processor = self.video_device.CreateVideoProcessor(&enumerator, 0)?;

        // Ausgang: RGB voller Bereich (Eingang wird pro Bild gesetzt)
        let output_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 };
        self.video_context.VideoProcessorSetOutputColorSpace(&processor, &output_cs);
        self.video_context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
        self.video_context
            .VideoProcessorSetStreamFrameFormat(&processor, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);

        let td = D3D11_TEXTURE2D_DESC {
            Width: self.width,
            Height: self.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..Default::default()
        };
        let mut out = None;
        self.device.CreateTexture2D(&td, None, Some(&mut out))?;
        let out = out.unwrap();
        let od = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
        };
        let mut out_view = None;
        self.video_device
            .CreateVideoProcessorOutputView(&out, &enumerator, &od, Some(&mut out_view))?;
        self.proc_ = Some(Processor { in_w, in_h, enumerator, processor, out, out_view: out_view.unwrap() });
        Ok(())
    }

    /// Software-Fall: NV12 aus dem Speicher in eine Textur kopieren.
    unsafe fn upload_nv12(&mut self, buffer: &IMFMediaBuffer) -> Result<ID3D11Texture2D> {
        let cur = self.mft.GetOutputCurrentType(0)?;
        let size = cur.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (w, h) = ((size >> 32) as u32, (size & 0xffff_ffff) as u32);
        let stride = cur.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32 as u32).unwrap_or(w);
        let need_new = !matches!(&self.upload, Some((_, uw, uh)) if *uw == w && *uh == h);
        if need_new {
            let td = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let mut t = None;
            self.device.CreateTexture2D(&td, None, Some(&mut t))?;
            self.upload = Some((t.unwrap(), w, h));
        }
        let tex = self.upload.as_ref().unwrap().0.clone();
        let mut ptr = std::ptr::null_mut();
        let mut len = 0u32;
        buffer.Lock(&mut ptr, None, Some(&mut len))?;
        let ctx = self.device.GetImmediateContext()?;
        ctx.UpdateSubresource(&tex, 0, None, ptr as *const _, stride, 0);
        buffer.Unlock()?;
        Ok(tex)
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe {
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
        }
    }
}
