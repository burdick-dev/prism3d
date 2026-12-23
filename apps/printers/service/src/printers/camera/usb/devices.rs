//! Inventory reads sysfs metadata only. Match a container's mapped node
//! by device number: /dev/video0 inside may be /dev/video4 on the host.

use std::path::PathBuf;

use serde::Serialize;
use uuid::Uuid;

#[derive(Serialize)]
pub(super) struct Device {
    pub id: Uuid,
    name: String,
    #[serde(skip)]
    pub path: Option<PathBuf>,
}

impl Device {
    pub(super) fn pattern() -> Self {
        Self {
            id: Uuid::new_v5(&Uuid::NAMESPACE_URL, b"prism3d:usb:test-pattern"),
            name: "USB test pattern".into(),
            path: None,
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) fn connected() -> Vec<Device> {
    Vec::new()
}

#[cfg(target_os = "linux")]
pub(super) fn connected() -> Vec<Device> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    scan(Path::new("/dev"), Path::new("/sys/dev/char"), |path| {
        let meta = path.symlink_metadata().ok()?;
        let dev = meta.rdev();
        (meta.file_type().is_char_device() && rustix::fs::major(dev) == 81)
            .then(|| rustix::fs::minor(dev))
    })
}

#[cfg(any(target_os = "linux", test))]
use std::path::Path;

#[cfg(any(target_os = "linux", test))]
fn scan(dev: &Path, sys: &Path, video_minor: impl Fn(&Path) -> Option<u32>) -> Vec<Device> {
    let Ok(entries) = dev.read_dir() else {
        return Vec::new();
    };
    let mut devices: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            let number = name.strip_prefix("video")?.parse::<u32>().ok()?;
            if name != format!("video{number}") {
                return None;
            }
            let minor = video_minor(&path)?;
            let node = sys.join(format!("81:{minor}")).canonicalize().ok()?;
            describe(path, &node)
        })
        .collect();
    devices.sort_by(|a, b| a.path.cmp(&b.path));
    devices
}

#[cfg(any(target_os = "linux", test))]
fn attribute(directory: &Path, key: &str) -> Option<String> {
    let value = std::fs::read_to_string(directory.join(key)).ok()?;
    let value = value.trim();
    (!value.is_empty() && !value.chars().any(char::is_control)).then(|| value.to_owned())
}

#[cfg(any(target_os = "linux", test))]
fn describe(path: PathBuf, node: &Path) -> Option<Device> {
    // UVC also registers a metadata node. Only offer the primary video
    // interface, not a codec or arbitrary character file.
    if attribute(node, "index")? != "0" {
        return None;
    }
    let interface = node.parent()?.parent()?;
    if attribute(interface, "bInterfaceClass")? != "0e" {
        return None;
    }
    let usb = interface.parent()?;
    let vendor = attribute(usb, "idVendor")?;
    let product = attribute(usb, "idProduct")?;
    let serial = attribute(usb, "serial").unwrap_or_default();
    // Bind even duplicate/absent serials to their port. Never key by videoN,
    // which is assigned in enumeration order and can change on reconnect.
    let identity = format!(
        "prism3d:usb:{}:{vendor}:{product}:{serial}",
        interface.to_str()?
    );
    let id = Uuid::new_v5(&Uuid::NAMESPACE_URL, identity.as_bytes());
    let label = attribute(usb, "product").unwrap_or_else(|| "USB camera".to_owned());
    let name = format!(
        "{} · {}",
        label.chars().take(80).collect::<String>(),
        &id.to_string()[..8]
    );
    Some(Device {
        id,
        name,
        path: Some(path),
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs::{create_dir_all, write};
    use std::os::unix::fs::symlink;

    #[test]
    fn mapped_nodes_match_by_minor_and_only_expose_a_label_and_stable_id() {
        let root = tempfile::tempdir().unwrap();
        let dev = root.path().join("dev");
        let sys = root.path().join("sys");
        let usb = root.path().join("devices/usb1/1-2");
        let interface = usb.join("1-2:1.0");
        let node = interface.join("video4linux/video4");
        for folder in [&node, &dev, &sys] {
            create_dir_all(folder).unwrap();
        }
        write(usb.join("idVendor"), "1234\n").unwrap();
        write(usb.join("idProduct"), "5678\n").unwrap();
        write(usb.join("serial"), "private-serial\n").unwrap();
        write(usb.join("product"), "Fixture camera\n").unwrap();
        write(interface.join("bInterfaceClass"), "0e\n").unwrap();
        write(node.join("index"), "0\n").unwrap();
        symlink(&node, sys.join("81:4")).unwrap();
        for name in [
            "video0",
            "video4",
            "video01",
            "video",
            "video-1",
            "video5.txt",
            "tty0",
        ] {
            write(dev.join(name), "").unwrap();
        }
        let scan_as = |mapped: &str| scan(&dev, &sys, |p| (p == dev.join(mapped)).then_some(4));
        let found = scan_as("video0");
        assert_eq!(found.len(), 1);
        let first = &found[0];
        assert_eq!(first.path.as_deref(), Some(dev.join("video0").as_path()));
        let short_id = first.id.to_string()[..8].to_owned();
        assert_eq!(first.name, format!("Fixture camera · {short_id}"));
        // Only the id and the name are told, so neither the serial nor the device node is.
        assert_eq!(
            serde_json::to_value(first).unwrap(),
            serde_json::json!({"id": first.id, "name": first.name})
        );
        let id = first.id;
        write(dev.join("video7"), "").unwrap();
        assert_eq!(scan_as("video7")[0].id, id);
        write(usb.join("serial"), "replacement").unwrap();
        assert_ne!(scan_as("video0")[0].id, id);
        write(node.join("index"), "1").unwrap();
        assert!(scan_as("video0").is_empty());
        write(node.join("index"), "0").unwrap();
        write(interface.join("bInterfaceClass"), "01").unwrap();
        assert!(scan_as("video0").is_empty());
        assert!(scan(&root.path().join("absent"), &sys, |_| None).is_empty());
    }
}
