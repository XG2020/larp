//! Public headers in XeSS SDK v3.0.2, inc/xess_fg and inc/xell.

use super::*;
use windows::Win32::Graphics::Dxgi::DXGI_SWAP_CHAIN_FULLSCREEN_DESC;
use windows::core::GUID;
use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};

pub(super) const UI_MODE_NONE: i32 = 1;
pub(super) const INIT_INVERTED_DEPTH: u32 = 1 << 0;
pub(super) const INIT_JITTERED_MV: u32 = 1 << 4;
pub(super) const RES_DEPTH: i32 = 1;
pub(super) const RES_MOTION_VECTOR: i32 = 2;
pub(super) const WARNING_MISSING_PRESENT_STATUS: i32 = 5;
pub(super) const LOG_WARNING: i32 = 2;
pub(super) const LOG_ERROR: i32 = 3;
const RES_BACKBUFFER: i32 = 4;
const VALID_UNTIL_PRESENT: i32 = 0;
const VALID_ONLY_NOW: i32 = 1;

type Handle = *mut c_void;

#[repr(C)]
#[derive(Default)]
pub(super) struct Init {
    pub swap_chain: Handle,
    pub flags: u32,
    pub max_interpolated_frames: u32,
    pub creation_node_mask: u32,
    pub visible_node_mask: u32,
    pub temp_buffer_heap: Handle,
    pub buffer_offset: u64,
    pub temp_texture_heap: Handle,
    pub texture_offset: u64,
    pub pipeline_library: Handle,
    pub ui_mode: i32,
}

#[repr(C)]
#[derive(Default)]
pub(super) struct Properties {
    pub descriptors: u32,
    pub temp_buffer_heap: u64,
    pub temp_texture_heap: u64,
    pub constants_buffer: u64,
    pub max_supported_interpolations: u32,
}

#[repr(C)]
pub(super) struct Constants {
    pub view: [[f32; 4]; 4],
    pub projection: [[f32; 4]; 4],
    pub jitter: [f32; 2],
    pub motion_scale: [f32; 2],
    pub reset_history: u32,
    pub frame_ms: f32,
}

#[repr(C)]
pub(super) struct Resource {
    kind: i32,
    validity: i32,
    base: [u32; 2],
    size: [u32; 2],
    resource: Handle,
    incoming_state: i32,
}

impl Resource {
    pub fn input(kind: i32, resource: Handle, size: [u32; 2], incoming_state: i32) -> Self {
        Self {
            kind,
            validity: VALID_ONLY_NOW,
            base: [0; 2],
            size,
            resource,
            incoming_state,
        }
    }

    pub fn picture([x, y, width, height]: [u32; 4]) -> Self {
        Self {
            kind: RES_BACKBUFFER,
            validity: VALID_UNTIL_PRESENT,
            base: [x, y],
            size: [width, height],
            resource: null_mut(),
            incoming_state: 0,
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub(super) struct PresentStatus {
    pub frames: u32,
    pub result: i32,
    pub enabled: u32,
}

#[repr(C)]
pub(super) struct SleepParams {
    pub minimum_interval_us: u32,
    pub flags: u32,
}

#[repr(C)]
#[derive(Default)]
struct Version {
    major: u16,
    minor: u16,
    patch: u16,
    reserved: u16,
}

const _: () = {
    assert!(size_of::<Init>() == 72);
    assert!(size_of::<Properties>() == 40);
    assert!(size_of::<Constants>() == 152);
    assert!(size_of::<Resource>() == 40);
    assert!(std::mem::offset_of!(Resource, resource) == 24);
    assert!(size_of::<PresentStatus>() == 12);
    assert!(size_of::<SleepParams>() == 8);
    assert!(size_of::<Version>() == 8);
};

pub(super) fn sdk(code: i32, operation: &str) -> Result<(), String> {
    if code < 0 {
        return Err(format!("{operation} returned {code}"));
    }
    if code > 0 {
        tracing::warn!(operation, code, "Intel SDK warning");
    }
    Ok(())
}

struct Library(usize);

impl Library {
    fn load(path: &Path) -> Result<Self, String> {
        if !path.is_absolute() || !path.is_file() {
            return Err(format!("Intel runtime not found at {}", path.display()));
        }
        let signature = crate::slfg::authenticode_status(path);
        if signature != 0 {
            return Err(format!(
                "{} is not validly signed ({signature:#010x})",
                path.display()
            ));
        }
        let path_w: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a full NUL-terminated path with dependencies restricted to
        // its directory and System32.
        let module = unsafe {
            LoadLibraryExW(
                path_w.as_ptr(),
                null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if module.is_null() {
            return Err(format!(
                "{} could not be loaded ({})",
                path.display(),
                std::io::Error::last_os_error()
            ));
        }
        Ok(Self(module as usize))
    }

    fn symbol(&self, name: &CStr) -> Result<*const c_void, String> {
        // SAFETY: the module lives while its API does, and the name is a C string.
        unsafe { GetProcAddress(self.0 as _, name.as_ptr().cast()) }
            .map(|func| func as *const c_void)
            .ok_or_else(|| format!("Intel runtime is missing {}", name.to_string_lossy()))
    }

    fn version(&self, export_name: &CStr, name: &str) -> Result<(), String> {
        let symbol = self.symbol(export_name)?;
        // SAFETY: both official GetVersion exports take the same layout.
        let version_fn: unsafe extern "C" fn(*mut Version) -> i32 =
            unsafe { std::mem::transmute(symbol) };
        let mut version = Version::default();
        // SAFETY: the SDK writes one version.
        sdk(
            unsafe { version_fn(&mut version) },
            &export_name.to_string_lossy(),
        )?;
        if (version.major, version.minor) != (1, 3) {
            return Err(format!(
                "{name} {}.{}.{} is outside the supported 1.3 runtime API",
                version.major, version.minor, version.patch
            ));
        }
        tracing::info!(
            name,
            major = version.major,
            minor = version.minor,
            patch = version.patch,
            "Intel SDK runtime"
        );
        Ok(())
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: the library owns this reference.
        unsafe { FreeLibrary(self.0 as _) };
    }
}

macro_rules! sdk_export {
    ($lib:ident, $name:literal) => {{
        let symbol = $lib.symbol($name)?;
        // SAFETY: the field's signature matches this export in the v3.0.2 header.
        unsafe { std::mem::transmute(symbol) }
    }};
}

pub(super) struct XeLl {
    pub create: unsafe extern "C" fn(Handle, *mut Handle) -> i32,
    pub destroy: unsafe extern "C" fn(Handle) -> i32,
    pub set_sleep: unsafe extern "C" fn(Handle, *const SleepParams) -> i32,
    pub sleep: unsafe extern "C" fn(Handle, u32) -> i32,
    pub marker: unsafe extern "C" fn(Handle, u32, u32) -> i32,
    _lib: Library,
}

impl XeLl {
    pub fn load(path: &Path) -> Result<Self, String> {
        let lib = Library::load(path)?;
        lib.version(c"xellGetVersion", "XeLL")?;
        Ok(Self {
            create: sdk_export!(lib, c"xellD3D12CreateContext"),
            destroy: sdk_export!(lib, c"xellDestroyContext"),
            set_sleep: sdk_export!(lib, c"xellSetSleepMode"),
            sleep: sdk_export!(lib, c"xellSleep"),
            marker: sdk_export!(lib, c"xellAddMarkerData"),
            _lib: lib,
        })
    }
}

pub(super) struct XeFg {
    pub create: unsafe extern "C" fn(Handle, *mut Handle) -> i32,
    pub destroy: unsafe extern "C" fn(Handle) -> i32,
    pub bind_latency: unsafe extern "C" fn(Handle, Handle) -> i32,
    pub properties: unsafe extern "C" fn(Handle, *mut Properties) -> i32,
    pub init: unsafe extern "C" fn(
        Handle,
        HWND,
        *const DXGI_SWAP_CHAIN_DESC1,
        *const DXGI_SWAP_CHAIN_FULLSCREEN_DESC,
        Handle,
        Handle,
        *const Init,
    ) -> i32,
    pub swap_chain: unsafe extern "C" fn(Handle, *const GUID, *mut Handle) -> i32,
    pub constants: unsafe extern "C" fn(Handle, u32, *const Constants) -> i32,
    pub tag: unsafe extern "C" fn(Handle, Handle, u32, *const Resource) -> i32,
    pub enable: unsafe extern "C" fn(Handle, u32) -> i32,
    pub present_id: unsafe extern "C" fn(Handle, u32) -> i32,
    pub status: unsafe extern "C" fn(Handle, *mut PresentStatus) -> i32,
    pub logging: unsafe extern "C" fn(
        Handle,
        i32,
        unsafe extern "C" fn(*const std::ffi::c_char, i32, Handle),
        Handle,
    ) -> i32,
    _lib: Library,
}

impl XeFg {
    pub fn load(path: &Path) -> Result<Self, String> {
        let lib = Library::load(path)?;
        lib.version(c"xefgSwapChainGetVersion", "XeFG")?;
        Ok(Self {
            create: sdk_export!(lib, c"xefgSwapChainD3D12CreateContext"),
            destroy: sdk_export!(lib, c"xefgSwapChainDestroy"),
            bind_latency: sdk_export!(lib, c"xefgSwapChainSetLatencyReduction"),
            properties: sdk_export!(lib, c"xefgSwapChainGetProperties"),
            init: sdk_export!(lib, c"xefgSwapChainD3D12InitFromSwapChainDesc"),
            swap_chain: sdk_export!(lib, c"xefgSwapChainD3D12GetSwapChainPtr"),
            constants: sdk_export!(lib, c"xefgSwapChainTagFrameConstants"),
            tag: sdk_export!(lib, c"xefgSwapChainD3D12TagFrameResource"),
            enable: sdk_export!(lib, c"xefgSwapChainSetEnabled"),
            present_id: sdk_export!(lib, c"xefgSwapChainSetPresentId"),
            status: sdk_export!(lib, c"xefgSwapChainGetLastPresentStatus"),
            logging: sdk_export!(lib, c"xefgSwapChainSetLoggingCallback"),
            _lib: lib,
        })
    }
}
