//! Native Windows cached blobs belong to one adapter, driver and PIX mode.
//! An incomplete identity permits reuse only within this process.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_ADAPTER_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DisplayConfigGetDeviceInfo,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_REMOTE, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter3,
    IDXGIDevice,
};
use windows::core::Interface;

#[derive(Clone, Copy)]
struct WindowsIdentity {
    adapter: [u8; 32],
    driver: u64,
    pix: bool,
}

static IDENTITY: OnceLock<Option<WindowsIdentity>> = OnceLock::new();
static STORE: OnceLock<Store> = OnceLock::new();

#[cfg(test)]
pub(super) fn test_disk_scope() {
    let _ = IDENTITY.set(Some(WindowsIdentity {
        adapter: [1; 32],
        driver: 1,
        pix: false,
    }));
}

pub(super) struct Store {
    pub(super) entries: Option<PathBuf>,
    memory: Mutex<HashMap<String, Arc<[u8]>>>,
}

impl Store {
    fn new(root: &Path, identity: Option<WindowsIdentity>) -> Self {
        let entries = identity.map(|identity| {
            let adapter = blake3::Hash::from_bytes(identity.adapter);
            let mode = if identity.pix { "pix" } else { "plain" };
            root.join(format!(
                "blobs-windows-v1-{adapter}-{:016x}-{mode}",
                identity.driver
            ))
        });
        Self {
            entries,
            memory: Mutex::default(),
        }
    }

    pub(super) fn get(&self, name: &str) -> Option<Arc<[u8]>> {
        self.memory
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(name)
            .cloned()
    }

    pub(super) fn keep(&self, name: &str, blob: Arc<[u8]>) {
        self.memory
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(name.to_owned(), blob);
    }
}

pub(super) fn store() -> Option<&'static Store> {
    if crate::host::on_wine() {
        return None;
    }
    let root = super::DIR.get()?;
    Some(STORE.get_or_init(|| Store::new(root, IDENTITY.get().copied().flatten())))
}

pub(crate) fn set_windows_adapter(adapter: Option<&IDXGIAdapter3>, pix: bool) {
    if crate::host::on_wine() {
        return;
    }
    let _ = IDENTITY.set(adapter.and_then(|adapter| identity(adapter, pix)));
}

fn identity(adapter: &IDXGIAdapter3, pix: bool) -> Option<WindowsIdentity> {
    // SAFETY: a live DXGI adapter returns a descriptor of value fields.
    let desc = unsafe { adapter.GetDesc1() }.ok()?;
    let mut name = DISPLAYCONFIG_ADAPTER_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
            size: size_of::<DISPLAYCONFIG_ADAPTER_NAME>() as u32,
            adapterId: desc.AdapterLuid,
            id: 0,
        },
        ..Default::default()
    };
    // SAFETY: the header begins a writable packet of the declared size.
    if unsafe { DisplayConfigGetDeviceInfo((&raw mut name).cast()) } != 0 {
        return None;
    }
    // SAFETY: DXGI reports the selected adapter's driver package version for this IID.
    let driver = unsafe { adapter.CheckInterfaceSupport(&IDXGIDevice::IID) }.ok()? as u64;
    adapter_identity(&desc, &name.adapterDevicePath, driver, pix)
}

fn adapter_identity(
    desc: &DXGI_ADAPTER_DESC1,
    name: &[u16],
    driver: u64,
    pix: bool,
) -> Option<WindowsIdentity> {
    if desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 | DXGI_ADAPTER_FLAG_REMOTE.0) as u32 != 0
        || desc.VendorId == 0
        || desc.DeviceId == 0
        || driver == 0
    {
        return None;
    }
    let end = name
        .iter()
        .position(|&unit| unit == 0)
        .filter(|&end| end != 0)?;
    let mut hash = blake3::Hasher::new();
    for id in [desc.VendorId, desc.DeviceId, desc.SubSysId, desc.Revision] {
        hash.update(&id.to_le_bytes());
    }
    for &unit in &name[..end] {
        let unit = u8::try_from(unit).map_or(unit, |ascii| u16::from(ascii.to_ascii_lowercase()));
        hash.update(&unit.to_le_bytes());
    }
    Some(WindowsIdentity {
        adapter: *hash.finalize().as_bytes(),
        driver,
        pix,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_blob_scopes_separate_adapters_drivers_and_pix() {
        let root = Path::new("cache");
        let a = WindowsIdentity {
            adapter: [1; 32],
            driver: 10,
            pix: false,
        };
        let entries = Store::new(root, Some(a)).entries.unwrap();
        for b in [
            WindowsIdentity {
                adapter: [2; 32],
                ..a
            },
            WindowsIdentity { driver: 20, ..a },
            WindowsIdentity { pix: true, ..a },
        ] {
            assert_ne!(entries, Store::new(root, Some(b)).entries.unwrap());
        }
        assert_eq!(entries, Store::new(root, Some(a)).entries.unwrap());
    }

    #[test]
    fn legacy_windows_blobs_are_ignored_and_incomplete_identity_reuses_only_memory() {
        let root = std::env::temp_dir().join(format!("vodka-native-scope-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for folder in ["blobs", "blobs-pix"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            std::fs::write(root.join(folder).join("pso"), b"legacy blob").unwrap();
        }
        let memory = Store::new(&root, None);
        assert!(memory.entries.is_none());
        assert!(memory.get("pso").is_none());
        memory.keep("pso", Arc::from(b"current blob".as_slice()));
        assert_eq!(memory.get("pso").unwrap().as_ref(), b"current blob");
        assert!(Store::new(&root, None).get("pso").is_none());
        for pix in [false, true] {
            let store = Store::new(
                &root,
                Some(WindowsIdentity {
                    adapter: [1; 32],
                    driver: 10,
                    pix,
                }),
            );
            assert!(!store.entries.as_ref().unwrap().exists());
            assert_eq!(
                std::fs::read(
                    root.join(if pix { "blobs-pix" } else { "blobs" })
                        .join("pso")
                )
                .unwrap(),
                b"legacy blob"
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn device_instance_identity_is_stable_across_boot_luid_changes() {
        let mut desc = DXGI_ADAPTER_DESC1 {
            VendorId: 1,
            DeviceId: 2,
            ..Default::default()
        };
        let a = adapter_identity(&desc, &[65, 0], 1, false).unwrap();
        desc.AdapterLuid.LowPart = 3;
        desc.AdapterLuid.HighPart = 4;
        assert_eq!(
            a.adapter,
            adapter_identity(&desc, &[97, 0], 1, false).unwrap().adapter
        );
        assert_ne!(
            a.adapter,
            adapter_identity(&desc, &[66, 0], 1, false).unwrap().adapter
        );
        assert!(adapter_identity(&desc, &[0], 1, false).is_none());
        assert!(adapter_identity(&desc, &[65, 0], 0, false).is_none());
    }
}
