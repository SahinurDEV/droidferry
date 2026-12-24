//! A look at everything on USB, to explain why a phone does not show up.

use std::fmt::Write;
use std::sync::Mutex;

use mtp_rs::MtpDevice;
use nusb::descriptors::TransferType;
use nusb::transfer::Direction;
use nusb::{DeviceId, DeviceInfo, MaybeFuture};

/// Apple's USB vendor id. iPhones show their photos in a way that looks like
/// file transfer, but they are not what DroidFerry is for.
pub const APPLE: u16 = 0x05ac;

/// USB vendor ids of companies whose Android phones are common. An unknown
/// maker is only a phone that DroidFerry cannot point out while it charges;
/// with file transfer on, every phone is found.
const PHONE_MAKERS: [u16; 21] = [
    0x18d1, // Google
    0x04e8, // Samsung
    0x2717, // Xiaomi
    0x12d1, // Huawei
    0x2a70, // OnePlus
    0x22d9, // Oppo, Realme
    0x2d95, // Vivo
    0x22b8, // Motorola
    0x0fce, // Sony
    0x1004, // LG
    0x0bb4, // HTC
    0x2e04, // Nokia (HMD)
    0x19d2, // ZTE
    0x0e8d, // MediaTek phones: Tecno, Infinix, Itel and others
    0x1782, // Unisoc phones
    0x05c6, // Qualcomm phones
    0x1bbb, // TCL, Alcatel
    0x2ae5, // Fairphone
    0x2a45, // Meizu
    0x2916, // Yota
    0x0489, // Foxconn
];

/// (class, subclass, protocol) of each interface.
type Interfaces = Vec<(u8, u8, u8)>;

fn interfaces(d: &DeviceInfo) -> Interfaces {
    d.interfaces()
        .map(|i| (i.class(), i.subclass(), i.protocol()))
        .collect()
}

fn looks_like_phone(vendor: u16, interfaces: &Interfaces) -> bool {
    let debugging = interfaces.contains(&(0xff, 0x42, 0x01));
    // Some phone makers also sell keyboards (3), printers (7), drives (8) and hubs (9).
    let other = interfaces.iter().any(|i| matches!(i.0, 3 | 7 | 8 | 9));
    debugging || (PHONE_MAKERS.contains(&vendor) && !other)
}

/// An interface as the device itself describes it.
struct Described {
    configuration: u8,
    ids: (u8, u8, u8),
    /// One bulk endpoint each way and one for events: what file transfer uses.
    three_endpoints: bool,
}

impl Described {
    fn offers_files(&self) -> bool {
        // Still-image class, or the vendor class that older Android uses.
        self.three_endpoints && matches!(self.ids, (6, 1, 1) | (0xff, 0xff, 0))
    }
}

/// Read every configuration from the device, also one that the computer has
/// not switched on. `None` if the device cannot be opened now.
fn described(d: &DeviceInfo) -> Option<Vec<Described>> {
    let device = d.open().wait().ok()?;
    let mut all = Vec::new();
    for config in device.configurations() {
        for interface in config.interfaces() {
            let Some(alt) = interface.alt_settings().next() else {
                continue;
            };
            let has = |direction, kind| {
                alt.endpoints()
                    .any(|e| e.direction() == direction && e.transfer_type() == kind)
            };
            all.push(Described {
                configuration: config.configuration_value(),
                ids: (alt.class(), alt.subclass(), alt.protocol()),
                three_endpoints: has(Direction::In, TransferType::Bulk)
                    && has(Direction::Out, TransferType::Bulk)
                    && has(Direction::In, TransferType::Interrupt),
            });
        }
    }
    Some(all)
}

/// Vendor and product ids of phones that offer their files although the
/// computer does not show it. macOS leaves some phones without a configuration
/// and then lists no interfaces for them, so they look as if they only charge.
pub fn hidden_file_transfer() -> Vec<(u16, u16)> {
    // What each plugged-in device turned out to be. Changing the USB mode on
    // the phone plugs it in anew, with a new id.
    static SEEN: Mutex<Vec<(DeviceId, bool)>> = Mutex::new(Vec::new());
    let all = devices().unwrap_or_default();
    let mut seen = SEEN.lock().unwrap();
    seen.retain(|(id, _)| all.iter().any(|d| d.id() == *id));
    let mut hidden = Vec::new();
    for d in &all {
        if d.vendor_id() == APPLE || !looks_like_phone(d.vendor_id(), &interfaces(d)) {
            continue;
        }
        let known = seen.iter().find(|(id, _)| *id == d.id()).map(|s| s.1);
        let offers = known.or_else(|| {
            let offers = described(d)?.iter().any(Described::offers_files);
            seen.push((d.id(), offers));
            Some(offers)
        });
        if offers == Some(true) {
            hidden.push((d.vendor_id(), d.product_id()));
        }
    }
    hidden
}

fn devices() -> Result<Vec<DeviceInfo>, nusb::Error> {
    Ok(nusb::list_devices().wait()?.collect())
}

/// Names of phones that are plugged in but do not offer their files.
/// `ready` holds the vendor and product ids of those that do.
pub fn charging_only(ready: &[(u16, u16)]) -> Vec<String> {
    devices()
        .unwrap_or_default()
        .iter()
        .filter(|d| !ready.contains(&(d.vendor_id(), d.product_id())))
        .filter(|d| looks_like_phone(d.vendor_id(), &interfaces(d)))
        .map(|d| d.product_string().unwrap_or("Android phone").to_owned())
        .collect()
}

/// What the computer sees on USB, as text for a bug report. No serial numbers.
pub fn report() -> String {
    let mut out = format!(
        "DroidFerry {} on {} {}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    if cfg!(target_os = "macos") {
        let version = std::process::Command::new("/usr/bin/sw_vers")
            .arg("-productVersion")
            .output();
        if let Ok(v) = version {
            let _ = write!(out, "macOS {}", String::from_utf8_lossy(&v.stdout));
        }
    }
    match MtpDevice::list_devices() {
        Ok(found) => {
            let _ = writeln!(out, "Phones with file transfer on: {}", found.len());
        }
        Err(e) => {
            let _ = writeln!(out, "Looking for phones failed: {e}");
        }
    }
    match devices() {
        Ok(all) => {
            let _ = writeln!(out, "USB devices: {}", all.len());
            for d in all {
                let _ = write!(
                    out,
                    "- {:04x}:{:04x} {} {}, class {:02x}, interfaces",
                    d.vendor_id(),
                    d.product_id(),
                    d.manufacturer_string().unwrap_or("?"),
                    d.product_string().unwrap_or("?"),
                    d.class()
                );
                let shown = interfaces(&d);
                for (class, sub, protocol) in &shown {
                    let _ = write!(out, " {class:02x}/{sub:02x}/{protocol:02x}");
                }
                out.push('\n');
                // For what may be a phone, also what the device says itself.
                if d.class() == 9 || !(shown.is_empty() || looks_like_phone(d.vendor_id(), &shown))
                {
                    continue;
                }
                match described(&d) {
                    Some(all) => {
                        let _ = write!(out, "  says itself:");
                        for i in all {
                            let (class, sub, protocol) = i.ids;
                            let _ = write!(
                                out,
                                " [{}] {class:02x}/{sub:02x}/{protocol:02x}{}",
                                i.configuration,
                                if i.three_endpoints { "*" } else { "" }
                            );
                        }
                        out.push('\n');
                    }
                    None => out.push_str("  could not be opened\n"),
                }
            }
        }
        Err(e) => {
            let _ = writeln!(out, "Reading the USB devices failed: {e}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{looks_like_phone, Described};

    #[test]
    fn knows_which_interfaces_offer_files() {
        let offers = |ids, three_endpoints| {
            Described {
                configuration: 1,
                ids,
                three_endpoints,
            }
            .offers_files()
        };
        assert!(offers((6, 1, 1), true)); // Android file transfer
        assert!(offers((0xff, 0xff, 0), true)); // older Android
        assert!(!offers((0xff, 0x42, 1), false)); // USB debugging
        assert!(!offers((0xff, 0xff, 0), false)); // some other vendor interface
        assert!(!offers((0xff, 0, 0), true)); // a modem port
    }

    #[test]
    fn tells_charging_phones_from_other_devices() {
        assert!(looks_like_phone(0x18d1, &vec![(0xff, 0x42, 1)]));
        assert!(looks_like_phone(0x04e8, &vec![])); // charging, no interface at all
        assert!(looks_like_phone(0x1234, &vec![(0xff, 0x42, 1)])); // unknown maker, debugging on
        assert!(!looks_like_phone(0x04e8, &vec![(8, 6, 0x50)])); // a Samsung drive
        assert!(!looks_like_phone(0x05ac, &vec![(3, 1, 1)])); // an Apple keyboard
    }
}
