//! The demo phone: a virtual MTP device backed by a folder on this computer,
//! for trying the app (and taking screenshots) without a phone.

use std::io;
use std::path::{Path, PathBuf};

use mtp_rs::virtual_device::{VirtualDeviceConfig, VirtualStorageConfig};
use mtp_rs::{Error, MtpDevice, UtcOffset};

const PHOTOS: [(&str, &[u8]); 4] = [
    (
        "river-morning.jpg",
        include_bytes!("../demo/river-morning.jpg"),
    ),
    (
        "night-crossing.jpg",
        include_bytes!("../demo/night-crossing.jpg"),
    ),
    ("green-hills.jpg", include_bytes!("../demo/green-hills.jpg")),
    ("sunset-pier.jpg", include_bytes!("../demo/sunset-pier.jpg")),
];

pub fn default_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("DroidFerry")
        .join("demo-phone")
}

/// Create the sample files, unless an earlier run already did.
pub fn prepare(dir: &Path) -> io::Result<()> {
    if dir.exists() {
        return Ok(());
    }
    for folder in [
        "Android",
        "DCIM/Camera",
        "Documents",
        "Download",
        "Movies",
        "Music",
        "Pictures",
    ] {
        std::fs::create_dir_all(dir.join(folder))?;
    }
    for (name, bytes) in PHOTOS {
        std::fs::write(dir.join("DCIM/Camera").join(name), bytes)?;
    }
    std::fs::write(
        dir.join("Documents/Welcome.txt"),
        "This is the DroidFerry demo phone. Its files live in a cache folder on your computer.\n",
    )?;
    // Big enough to watch the progress bar move.
    std::fs::File::create(dir.join("Movies/sample-64MB.bin"))?.set_len(64 << 20)
}

pub async fn open(dir: &Path) -> Result<MtpDevice, Error> {
    MtpDevice::builder()
        .open_virtual(VirtualDeviceConfig {
            manufacturer: "DroidFerry".into(),
            model: "Demo phone".into(),
            serial: "demo".into(),
            storages: vec![VirtualStorageConfig {
                description: "Internal storage".into(),
                capacity: 64 << 30,
                backing_dir: dir.to_owned(),
                read_only: false,
            }],
            utc_offset: UtcOffset::from_minutes(
                (chrono::Local::now().offset().local_minus_utc() / 60) as i16,
            )
            .unwrap_or(UtcOffset::UTC),
            ..Default::default()
        })
        .await
}
