//! Prüft, ob das Netzwerk in Windows auf „Öffentlich“ steht.
//!
//! Häufigster Grund, warum das iPhone den PC nicht findet: In öffentlichen Netzwerken blockt
//! Windows die Gerätesuche (mDNS) und die Firewall-Regel des Setups gilt nur für private Netze.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::NetworkListManager::*;
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
use windows::Win32::System::Com::*;

/// Name des Netzwerks mit Internetzugang, das auf „Öffentlich“ steht (None = alles in Ordnung)
pub type Shared = Arc<Mutex<Option<String>>>;

/// Netzwerke mit Internetzugang, die auf „Öffentlich“ stehen.
/// Virtuelle Adapter (VPN, Hyper-V …) ohne Internet werden ignoriert, die stehen oft auf öffentlich.
pub unsafe fn public_network() -> Option<String> {
    let nlm: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok()?;
    let list = nlm.GetNetworks(NLM_ENUM_NETWORK_CONNECTED).ok()?;
    loop {
        let mut one = [None];
        let mut got = 0u32;
        if list.Next(&mut one, Some(&mut got)).is_err() || got == 0 {
            return None;
        }
        let net = one[0].take()?;
        let internet = net
            .GetConnectivity()
            .is_ok_and(|c| c.0 & (NLM_CONNECTIVITY_IPV4_INTERNET.0 | NLM_CONNECTIVITY_IPV6_INTERNET.0) != 0);
        if internet && net.GetCategory().is_ok_and(|c| c == NLM_NETWORK_CATEGORY_PUBLIC) {
            let name = net.GetName().map(|n| n.to_string()).unwrap_or_default();
            return Some(if name.is_empty() { "Netzwerk".into() } else { name });
        }
    }
}

/// Ist das USB-Netzwerk des iPhones da (Persönlicher Hotspot per Kabel, „Apple Mobile Device Ethernet“)
/// und hat es eine Adresse? Dann läuft AirPlay über das Kabel (airplay-bridge antwortet nur dort).
pub fn usb_hotspot() -> bool {
    unsafe {
        let mut len: u32 = 16 * 1024;
        for _ in 0..3 {
            let mut buf = vec![0u8; len as usize];
            let list = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
            let r = GetAdaptersAddresses(AF_INET.0 as u32, GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER, None, Some(list), &mut len);
            if r == 111 {
                continue; // ERROR_BUFFER_OVERFLOW: größerer Puffer
            }
            if r != 0 {
                return false;
            }
            let mut a = list as *const IP_ADAPTER_ADDRESSES_LH;
            while !a.is_null() {
                let ad = &*a;
                let desc = ad.Description.to_string().unwrap_or_default();
                if ad.OperStatus == IfOperStatusUp && desc.contains("Apple Mobile Device Ethernet") {
                    let mut u = ad.FirstUnicastAddress;
                    while !u.is_null() {
                        let sa = (*u).Address.lpSockaddr;
                        if !sa.is_null() && (*sa).sa_family == AF_INET {
                            let ip = u32::from_be((*(sa as *const SOCKADDR_IN)).sin_addr.S_un.S_addr);
                            if ip >> 16 != 0xa9fe {
                                return true; // keine 169.254.x.x-Notadresse: Hotspot hat eine Adresse vergeben
                            }
                        }
                        u = (*u).Next;
                    }
                }
                a = ad.Next;
            }
            return false;
        }
        false
    }
}

/// Prüft im Hintergrund: „Öffentlich“ alle 15 s, USB-Netzwerk des iPhones alle 3 s.
/// Bei einer Änderung wird `wake()` aufgerufen.
pub fn watch(shared: Shared, usb: Arc<AtomicBool>, wake: impl Fn() + Send + 'static) {
    let _ = std::thread::Builder::new().name("netz".into()).spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mut round = 0u32;
        loop {
            let mut changed = false;
            #[allow(clippy::manual_is_multiple_of)] // läuft auch mit älterem Rust
            if round % 5 == 0 {
                let now = public_network();
                changed |= match shared.lock() {
                    Ok(mut s) if *s != now => {
                        *s = now;
                        true
                    }
                    _ => false,
                };
            }
            let u = usb_hotspot();
            changed |= usb.swap(u, Ordering::Relaxed) != u;
            if changed {
                wake();
            }
            round = round.wrapping_add(1);
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}

/// Gibt es die Firewall-Freigabe des Setups für den AirPlay-Dienst? (None = konnte nicht prüfen)
pub fn firewall_rule() -> Option<bool> {
    let sys = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| r"C:\Windows".into());
    let mut c = std::process::Command::new(sys.join("System32").join("netsh.exe"));
    c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // genau so wie im Setup (Name mit Leerzeichen in Anführungszeichen)
        c.raw_arg(r#"advfirewall firewall show rule name="SynqX AirPlay""#);
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c.status().ok().map(|s| s.success())
}
