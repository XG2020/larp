//! Intel XeSS Super Resolution using the public D3D12 API from the XeSS SDK.
//! The title's existing upscaler bridge supplies its colour, depth and motion
//! textures and the host command list. XeSS is an explicit upscaler choice.

use std::ffi::{CStr, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::{
    D3D_SHADER_MODEL_6_4, D3D12_FEATURE_DATA_SHADER_MODEL, D3D12_FEATURE_SHADER_MODEL, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R16G16_FLOAT;
use windows::core::Interface;

use crate::ffx;
use crate::object::This;

const DLL: &str = "libxess.dll";
type Status = i32;
type RawContext = *mut c_void;
type Dims = [u32; 2];
const HIGH_RES_MV: u32 = 1 << 0;
const INVERTED_DEPTH: u32 = 1 << 1;
const LDR_INPUT_COLOR: u32 = 1 << 6;
const JITTERED_MV: u32 = 1 << 7;
const AUTO_EXPOSURE: u32 = 1 << 8;

// Public ABI from XeSS SDK v3.0.2 inc/xess/{xess.h,xess_d3d12.h}.
#[repr(C)]
struct Init {
    output: Dims,
    quality: i32,
    flags: u32,
    creation_node: u32,
    visible_node: u32,
    buffers: *mut c_void,
    buffer_offset: u64,
    textures: *mut c_void,
    texture_offset: u64,
    pipeline_library: *mut c_void,
}

#[repr(C)]
struct Execute {
    color: *mut c_void,
    velocity: *mut c_void,
    depth: *mut c_void,
    exposure_texture: *mut c_void,
    responsive_mask: *mut c_void,
    output: *mut c_void,
    jitter: [f32; 2],
    exposure_scale: f32,
    reset: u32,
    input: Dims,
    // Colour, motion, depth, responsive mask, reserved and output origins.
    origins: [[u32; 2]; 6],
    heap: *mut c_void,
    heap_offset: u32,
}

const _: () = {
    assert!(std::mem::size_of::<Init>() == 64);
    assert!(std::mem::size_of::<Execute>() == 136);
    assert!(std::mem::offset_of!(Execute, heap) == 120);
};

type Create = unsafe extern "C" fn(device: *mut c_void, context: *mut RawContext) -> Status;
type Destroy = unsafe extern "C" fn(context: RawContext) -> Status;
type GetInput = unsafe extern "C" fn(context: RawContext, output: *const Dims, quality: i32, optimal: *mut Dims, min: *mut Dims, max: *mut Dims) -> Status;
type Initialize = unsafe extern "C" fn(context: RawContext, params: *const Init) -> Status;
type Evaluate = unsafe extern "C" fn(context: RawContext, list: *mut c_void, params: *const Execute) -> Status;
type SetVelocity = unsafe extern "C" fn(context: RawContext, x: f32, y: f32) -> Status;
type SetExposure = unsafe extern "C" fn(context: RawContext, multiplier: f32) -> Status;

struct Api {
    create: Create,
    destroy: Destroy,
    get_input: GetInput,
    init: Initialize,
    execute: Evaluate,
    set_velocity: SetVelocity,
    set_exposure: SetExposure,
}

static LOCATION: OnceLock<Result<PathBuf, String>> = OnceLock::new();
static API: OnceLock<Result<Api, String>> = OnceLock::new();
static PROBE: OnceLock<Result<Mutex<Handle>, String>> = OnceLock::new();
static FAILED: OnceLock<String> = OnceLock::new();

pub(crate) fn runtime_folder() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let parent = exe.parent().ok_or("no runtime directory")?;
    Ok(std::env::var_os("LARP_XESS_PATH")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| parent.join("xess")))
}

fn location() -> Result<PathBuf, String> {
    let path = runtime_folder()?.join(DLL);
    if !path.is_absolute() || !path.is_file() {
        return Err(format!("XeSS-SR runtime not found at {}", path.display()));
    }
    let host = crate::host::host().ok_or("D3D12 host device is unavailable")?;
    let mut model = D3D12_FEATURE_DATA_SHADER_MODEL { HighestShaderModel: D3D_SHADER_MODEL_6_4 };
    // SAFETY: correctly sized storage for this feature query on a live device.
    unsafe {
        host.device.CheckFeatureSupport(D3D12_FEATURE_SHADER_MODEL, (&raw mut model).cast(), size_of::<D3D12_FEATURE_DATA_SHADER_MODEL>() as u32)
    }
    .map_err(|e| format!("D3D12 shader-model query failed: {e}"))?;
    if model.HighestShaderModel.0 < D3D_SHADER_MODEL_6_4.0 {
        return Err("XeSS-SR requires D3D12 Shader Model 6.4".into());
    }
    Ok(path)
}

/// Check the packaged SDK and adapter without loading XeSS until selected.
pub fn prepare() -> Result<String, String> {
    LOCATION.get_or_init(location).as_ref().map(|p| p.display().to_string()).map_err(Clone::clone)
}

fn load(path: &Path) -> Result<Api, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: full NUL-terminated path. Limit dependency search to this DLL's
    // directory and System32, outside the title and current directories.
    let dll = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if dll.is_null() {
        return Err(format!("{} could not be loaded: {}", path.display(), std::io::Error::last_os_error()));
    }
    let find = |name: &CStr| {
        // SAFETY: the live module and a NUL-terminated official export name.
        unsafe { GetProcAddress(dll, name.as_ptr().cast()) }.ok_or_else(|| format!("missing {}", name.to_string_lossy()))
    };
    // SAFETY: signatures from the XeSS SDK headers, with C layout above.
    let result = (|| unsafe {
        Ok(Api {
            create: std::mem::transmute(find(c"xessD3D12CreateContext")?),
            destroy: std::mem::transmute(find(c"xessDestroyContext")?),
            get_input: std::mem::transmute(find(c"xessGetOptimalInputResolution")?),
            init: std::mem::transmute(find(c"xessD3D12Init")?),
            execute: std::mem::transmute(find(c"xessD3D12Execute")?),
            set_velocity: std::mem::transmute(find(c"xessSetVelocityScale")?),
            set_exposure: std::mem::transmute(find(c"xessSetExposureMultiplier")?),
        })
    })();
    if result.is_err() {
        // SAFETY: no function pointers escape if an export was unavailable.
        unsafe { FreeLibrary(dll) };
    }
    // On success the module stays loaded for the process, as does API.
    result
}

fn api() -> Result<&'static Api, String> {
    API.get_or_init(|| match LOCATION.get_or_init(location) {
        Ok(path) => load(path),
        Err(why) => Err(why.clone()),
    })
    .as_ref()
    .map_err(Clone::clone)
}

fn check(operation: &str, result: Status) -> Result<(), String> {
    if result < 0 { Err(format!("XeSS-SR {operation} failed ({result})")) } else { Ok(()) }
}

/// All calls on a shared context take its mutex. Each recorded list keeps the
/// initialized context alive through execution, including after a mode switch.
struct Handle {
    api: &'static Api,
    context: usize,
}

impl Handle {
    fn create() -> Result<Self, String> {
        let api = api()?;
        let host = crate::host::host().ok_or("D3D12 host device is unavailable")?;
        let mut context = std::ptr::null_mut();
        // SAFETY: live D3D12 device and a slot for the new SDK context.
        check("create context", unsafe { (api.create)(host.device.as_raw(), &mut context) })?;
        if context.is_null() {
            return Err("XeSS-SR returned no context".into());
        }
        Ok(Self { api, context: context as usize })
    }

    fn raw(&self) -> RawContext {
        self.context as RawContext
    }

    fn input(&self, output: Dims, quality: i32) -> Result<Input, String> {
        let mut range = Input { optimal: [0; 2], min: [0; 2], max: [0; 2] };
        // SAFETY: live context, and size structures required by the public API.
        check("query input resolution", unsafe {
            (self.api.get_input)(self.raw(), &output, quality, &mut range.optimal, &mut range.min, &mut range.max)
        })?;
        Ok(range)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: this owns the SDK context and all recorded lists have released it.
        let result = unsafe { (self.api.destroy)(self.raw()) };
        if let Err(why) = check("destroy context", result) {
            tracing::warn!("{why}");
        }
    }
}

fn probe() -> Result<&'static Mutex<Handle>, &'static str> {
    PROBE.get_or_init(|| Handle::create().map(Mutex::new)).as_ref().map_err(String::as_str)
}

pub(crate) fn ready() -> bool {
    FAILED.get().is_none() && probe().is_ok()
}

pub(crate) fn reason() -> Option<&'static str> {
    FAILED.get().map(String::as_str).or_else(|| probe().err())
}

pub(crate) fn disable(why: String) {
    if FAILED.set(why.clone()).is_ok() {
        tracing::warn!(reason = why, "XeSS-SR: choosing an available fallback upscaler");
    }
}

/// The title's six presets use the corresponding XeSS 1.3+ fixed ratios. In
/// particular LARP Quality (1.5x) is Intel's Ultra Quality, rather than 1.7x.
fn quality(scale: f32) -> i32 {
    match scale {
        x if x >= 0.88 => 106, // native AA
        x if x >= 0.72 => 105, // 1.3x
        x if x >= 0.63 => 104, // 1.5x
        x if x >= 0.55 => 103, // 1.7x
        x if x >= 0.42 => 102, // 2.0x
        _ => 100,             // 3.0x
    }
}

#[derive(Clone, Copy)]
struct Input {
    optimal: Dims,
    min: Dims,
    max: Dims,
}

impl Input {
    fn contains(self, size: Dims) -> bool {
        (0..2).all(|i| size[i] != 0 && (self.min[i]..=self.max[i]).contains(&size[i]))
    }

    fn aligned(self) -> Option<Dims> {
        let side = |i: usize| {
            let low = self.min[i].max(1).div_ceil(16);
            let high = self.max[i] / 16;
            (low <= high).then(|| (self.optimal[i].saturating_add(8) / 16).clamp(low, high) * 16)
        };
        Some([side(0)?, side(1)?])
    }
}

pub(crate) fn render_size(output: Dims, scale: f32) -> Result<Dims, String> {
    let handle = probe().map_err(str::to_owned)?.lock().unwrap_or_else(|e| e.into_inner());
    handle.input(output, quality(scale))?.aligned()
        .ok_or_else(|| "XeSS-SR input range cannot be aligned to the title's 16-pixel grid at this size".into())
}

pub(crate) struct Context {
    runtime: Arc<Mutex<Runtime>>,
    dispatch_id: AtomicU64,
    output: Dims,
    input: Input,
    high_res: bool,
    hdr: bool,
}

struct Runtime {
    handle: Handle,
    next_id: u64,
}

impl Context {
    pub(crate) fn new(render: Dims, output: Dims, scale: f32, hdr: bool, high_res: bool, inverted: bool, jittered: bool) -> Result<Self, String> {
        let handle = Handle::create()?;
        let quality = quality(scale);
        let input = handle.input(output, quality)?;
        if !input.contains(render) {
            return Err(format!("XeSS-SR input {render:?} is outside {:?}..={:?}", input.min, input.max));
        }
        let flags = if hdr { AUTO_EXPOSURE } else { LDR_INPUT_COLOR }
            | if high_res { HIGH_RES_MV } else { 0 }
            | if inverted { INVERTED_DEPTH } else { 0 }
            | if jittered { JITTERED_MV } else { 0 };
        let init = Init {
            output, quality, flags, creation_node: 0, visible_node: 0,
            buffers: std::ptr::null_mut(), buffer_offset: 0,
            textures: std::ptr::null_mut(), texture_offset: 0, pipeline_library: std::ptr::null_mut(),
        };
        // SAFETY: a new context and parameters valid through the call. XeSS allocates its own storage.
        check("initialize", unsafe { (handle.api.init)(handle.raw(), &init) })?;
        tracing::info!(?render, ?output, quality, "XeSS-SR: initialized D3D12 upscaler");
        Ok(Self {
            runtime: Arc::new(Mutex::new(Runtime { handle, next_id: 0 })),
            dispatch_id: AtomicU64::new(0), output, input, high_res, hdr,
        })
    }
}

/// Main upscaler textures in colour, depth, vectors, output order. Reuse the
/// same camera input as the other upscalers when feeding frame generation.
pub(crate) struct Frame {
    pub resources: [ffx::Resource; 4],
    pub motion: crate::dlssfg::Dispatched,
    pub pre_exposure: f32,
}

fn fits(desc: D3D12_RESOURCE_DESC, dims: Dims) -> bool {
    desc.Width >= u64::from(dims[0]) && desc.Height >= dims[1]
}

use windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DESC;

/// True when the upscaled frame was recorded. False is a transient missing
/// resource/list, while Err reports an incompatible description or SDK failure.
pub(crate) fn dispatch(context: &Context, title_list: This, frame: Frame) -> Result<bool, String> {
    if !context.input.contains(frame.motion.render) || frame.motion.upscale != context.output {
        return Err("XeSS-SR dispatch dimensions changed outside its initialized input/output range".into());
    }
    let id = context.dispatch_id.fetch_add(1, Relaxed).wrapping_add(1);
    let mut result = Ok(false);
    crate::list::with_state(title_list, |list, state| {
        let resources = frame.resources.map(|r| r.resource as This);
        let found = resources.map(|r| if r.is_null() { None } else { crate::resource::host_resource(r) });
        let [Some(color), depth, Some(vectors), Some(output)] = found else { return };
        if !context.high_res && depth.is_none() {
            return;
        }
        // SAFETY: the live host textures are held via its resource registry.
        let (color_desc, vector_desc, output_desc) = unsafe { (color.GetDesc(), vectors.GetDesc(), output.GetDesc()) };
        let render = frame.motion.render;
        let mv_size = if context.high_res { context.output } else { render };
        if color_desc.Format != output_desc.Format || vector_desc.Format != DXGI_FORMAT_R16G16_FLOAT
            || !fits(color_desc, render) || !fits(vector_desc, mv_size) || !fits(output_desc, context.output)
            || (!context.high_res && depth.is_some_and(|r| !fits(unsafe { r.GetDesc() }, render)))
        {
            result = Err(format!("XeSS-SR unsupported textures: colour {:?}, vectors {:?}, output {:?}", color_desc.Format, vector_desc.Format, output_desc.Format));
            return;
        }

        let needs = [ffx::STATE_COMPUTE_READ, ffx::STATE_COMPUTE_READ, ffx::STATE_COMPUTE_READ, ffx::STATE_UNORDERED_ACCESS];
        let moved = std::array::from_fn::<_, 4, _>(|i| {
            (found[i].is_some() && frame.resources[i].state & needs[i] == 0)
                .then(|| (crate::fsr::legacy_state(frame.resources[i].state), crate::fsr::legacy_state(needs[i])))
        });
        for (i, transition) in moved.iter().enumerate() {
            if let Some((from, to)) = *transition {
                crate::barriers::title_transition(list, resources[i] as usize, u32::MAX, from, to);
            }
        }
        let host = [
            crate::dlss::input_resource(list, resources[0]),
            crate::dlss::input_resource(list, resources[1]),
            crate::dlss::input_resource(list, resources[2]),
            crate::dlss::output_resource(list, resources[3]),
        ];
        if let [Some(color), depth, Some(vectors), Some(output)] = host
            && (context.high_res || depth.is_some())
        {
            let mut runtime = context.runtime.lock().unwrap_or_else(|e| e.into_inner());
            let raw = runtime.handle.raw();
            let api = runtime.handle.api;
            let velocity = frame.motion.vectors_scale.map(|v| if v.is_finite() && v != 0.0 { v } else { 1.0 });
            let exposure = if context.hdr && frame.pre_exposure.is_finite() && frame.pre_exposure > 0.0 {
                frame.pre_exposure.recip()
            } else { 1.0 };
            let params = Execute {
                color: color.as_raw(), velocity: vectors.as_raw(),
                depth: depth.map(ID3D12Resource::as_raw).unwrap_or(std::ptr::null_mut()),
                exposure_texture: std::ptr::null_mut(), responsive_mask: std::ptr::null_mut(), output: output.as_raw(),
                jitter: frame.motion.jitter, exposure_scale: 1.0,
                reset: u32::from(frame.motion.reset || runtime.next_id != id),
                input: render, origins: [[0; 2]; 6], heap: std::ptr::null_mut(), heap_offset: 0,
            };
            // SAFETY: SDK context serialized by the mutex. Execute sees an open
            // host list and its tracked textures in the requested DX12 states.
            let evaluated = unsafe {
                check("set velocity scale", (api.set_velocity)(raw, velocity[0], velocity[1]))
                    .and_then(|_| check("set exposure multiplier", (api.set_exposure)(raw, exposure)))
                    .and_then(|_| check("record dispatch", (api.execute)(raw, list.list.as_raw(), &params)))
            };
            runtime.next_id = if evaluated.is_ok() { id.wrapping_add(1) } else { 0 };
            drop(runtime);
            state.after_foreign(list);
            list.hold(Box::new(context.runtime.clone()));
            if evaluated.is_ok() && id == 1 {
                tracing::info!(?render, output = ?context.output, "XeSS-SR: recorded the first upscaled frame");
            }
            result = evaluated.map(|_| true);
        }
        for (i, transition) in moved.iter().enumerate() {
            if let Some((from, to)) = *transition {
                crate::barriers::title_transition(list, resources[i] as usize, u32::MAX, to, from);
            }
        }
        if matches!(result, Ok(true)) {
            crate::dlssfg::dispatched(list, title_list, &frame.motion);
        }
    });
    result
}

#[cfg(test)]
mod tests {
    use super::{Input, quality};

    #[test]
    fn presets_map_to_the_published_fixed_ratios() {
        assert_eq!([1.0, 0.77, 0.667, 0.58, 0.5, 0.333].map(quality), [106, 105, 104, 103, 102, 100]);
    }

    #[test]
    fn align_input_only_within_the_sdk_range() {
        let ranges = Input { optimal: [1707, 960], min: [1260, 700], max: [2560, 1440] };
        assert_eq!(ranges.aligned(), Some([1712, 960]));
        assert!(ranges.contains([1712, 960]));
        assert!(!ranges.contains([1200, 960]));
        let aa = Input { optimal: [1920, 1080], min: [1920, 1080], max: [1920, 1080] };
        assert_eq!(aa.aligned(), None);
    }
}
