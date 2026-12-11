//! Native D3D12 Intel XeSS Frame Generation and its XeLL timeline.
//! The presenter owns the Intel context and releases the DXGI proxy before it.

use std::ffi::{CStr, c_char, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, ID3D12CommandQueue, ID3D12Device, ID3D12Fence,
    ID3D12GraphicsCommandList, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM,
    DXGI_FORMAT_R10G10B10A2_UNORM,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_PRESENT_ALLOW_TEARING, DXGI_SWAP_CHAIN_DESC1, IDXGIFactory2, IDXGISwapChain3,
};
use windows::core::Interface;

use self::abi::*;

mod abi;
#[cfg(test)]
mod hardware_test;

const PROVIDER_BUFFER_COUNT: u32 = 3;
const SWAP_CHAIN_WAIT: Duration = Duration::from_secs(2);

/// XeFG is a startup choice because it owns the swap chain.
pub fn requested() -> bool {
    static REQUESTED: OnceLock<bool> = OnceLock::new();
    *REQUESTED.get_or_init(|| {
        std::env::var("LARP_FG_BACKEND")
            .is_ok_and(|value| value.trim().eq_ignore_ascii_case("xefg"))
    })
}

static LATENCY: Mutex<Option<Arc<Latency>>> = Mutex::new(None);
static LIVE: AtomicBool = AtomicBool::new(false);
static UNAVAILABLE: OnceLock<String> = OnceLock::new();
static STOPPING: AtomicBool = AtomicBool::new(false);
static SHOWN: AtomicU32 = AtomicU32::new(1);
static SDK_RESULT: AtomicI32 = AtomicI32::new(0);
static TAGGED: AtomicBool = AtomicBool::new(false);
static PRESENT_ENABLED: AtomicBool = AtomicBool::new(false);
static REJECTED: AtomicBool = AtomicBool::new(false);
static PRESENTS: AtomicU64 = AtomicU64::new(0);
static GENERATED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn live() -> bool {
    LIVE.load(std::sync::atomic::Ordering::Acquire)
}

pub(crate) fn may_start() -> bool {
    requested() && UNAVAILABLE.get().is_none() && !stopping()
}

pub(crate) fn stopping() -> bool {
    STOPPING.load(std::sync::atomic::Ordering::Acquire)
}

/// Retire the presenter after the title's main thread returns.
pub fn finish() {
    if requested() {
        STOPPING.store(true, std::sync::atomic::Ordering::Release);
        crate::host::finish_xefg();
    }
}

pub(crate) fn note_unavailable(reason: String) {
    if UNAVAILABLE.set(reason).is_ok() {
        tracing::warn!(
            reason = UNAVAILABLE.get().unwrap().as_str(),
            "XeFG unavailable, using base-frame presentation"
        );
    }
}

pub(crate) fn buffers() -> u32 {
    PROVIDER_BUFFER_COUNT
}

pub(crate) fn supports_format(format: DXGI_FORMAT) -> bool {
    matches!(
        format,
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_R10G10B10A2_UNORM
    )
}

/// XeFG needs a synchronized present when the chain was made without tearing.
pub(crate) fn present_parameters(tearing: bool) -> (u32, DXGI_PRESENT) {
    if tearing {
        (0, DXGI_PRESENT_ALLOW_TEARING)
    } else {
        (1, DXGI_PRESENT(0))
    }
}

pub(crate) fn status(wanted: bool) -> Option<String> {
    use larp_core::i18n;
    if !requested() {
        return None;
    }
    if let Some(reason) = UNAVAILABLE.get() {
        return Some(i18n::format("status.xefg_unavailable", &[reason]));
    }
    if !wanted {
        return Some(i18n::text("status.xefg_off").to_owned());
    }
    if REJECTED.load(Relaxed) {
        return Some(i18n::text("status.xefg_incompatible_frame").to_owned());
    }
    if !live() {
        return Some(i18n::text("status.xefg_starting").to_owned());
    }
    if !TAGGED.load(Relaxed) {
        return Some(i18n::text("status.xefg_waiting_frame").to_owned());
    }
    Some(i18n::format(
        "status.xefg_presenting",
        &[&SHOWN.load(Relaxed), &SDK_RESULT.load(Relaxed)],
    ))
}

pub(crate) fn latency_status(wanted: bool) -> Option<String> {
    use larp_core::i18n;
    if !requested() {
        return None;
    }
    if let Some(reason) = UNAVAILABLE.get() {
        return Some(i18n::format("status.xefg_unavailable", &[reason]));
    }
    let key = if wanted && live() && PRESENT_ENABLED.load(Relaxed) {
        "status.xell_active"
    } else {
        "status.xell_waiting"
    };
    Some(i18n::text(key).to_owned())
}

pub(crate) fn line() {
    if live() {
        let presents = PRESENTS.swap(0, Relaxed);
        let generated = GENERATED.swap(0, Relaxed);
        if presents != 0 {
            tracing::info!(
                presents,
                generated,
                result = SDK_RESULT.load(Relaxed),
                "XeFG SDK present counts"
            );
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct InputFlags {
    pub depth_inverted: bool,
    pub vectors_jittered: bool,
}

#[cfg(test)]
impl Default for InputFlags {
    fn default() -> Self {
        Self {
            depth_inverted: true,
            vectors_jittered: false,
        }
    }
}

impl InputFlags {
    fn sdk(self) -> u32 {
        u32::from(self.depth_inverted) * INIT_INVERTED_DEPTH
            | u32::from(self.vectors_jittered) * INIT_JITTERED_MV
    }
}

pub(crate) struct Frame<'a> {
    pub depth: &'a ID3D12Resource,
    pub vectors: &'a ID3D12Resource,
    pub render: [u32; 2],
    pub vectors_size: [u32; 2],
    pub view: [[f32; 4]; 4],
    pub projection: [[f32; 4]; 4],
    pub jitter: [f32; 2],
    pub vectors_scale: [f32; 2],
    pub flags: InputFlags,
    pub reset: bool,
}

impl Frame<'_> {
    fn geometry(&self, output: [u32; 2], picture: [u32; 4]) -> Option<Geometry> {
        let geometry = Geometry {
            render: self.render,
            vectors: self.vectors_size,
            output,
            picture,
        };
        (geometry.valid()
            && fits(self.depth, geometry.render)
            && fits(self.vectors, geometry.vectors)
            && self.jitter.iter().all(|j| (-0.5..=0.5).contains(j))
            && self
                .vectors_scale
                .iter()
                .chain(self.view.iter().flatten())
                .chain(self.projection.iter().flatten())
                .all(|v| v.is_finite()))
        .then_some(geometry)
    }
}

/// Start the Intel chain with the conventions of the first input it can use.
pub(crate) fn input_flags(
    frame: Option<&Frame<'_>>,
    output: [u32; 2],
    picture: [u32; 4],
    format: DXGI_FORMAT,
) -> Option<InputFlags> {
    let flags = frame
        .filter(|_| supports_format(format))
        .and_then(|frame| frame.geometry(output, picture).map(|_| frame.flags));
    REJECTED.store(frame.is_some() && flags.is_none(), Relaxed);
    flags
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Geometry {
    render: [u32; 2],
    vectors: [u32; 2],
    output: [u32; 2],
    picture: [u32; 4],
}

impl Geometry {
    fn valid(self) -> bool {
        let [left, top, width, height] = self.picture;
        width != 0
            && height != 0
            && left
                .checked_add(width)
                .is_some_and(|edge| edge <= self.output[0])
            && top
                .checked_add(height)
                .is_some_and(|edge| edge <= self.output[1])
            && self
                .render
                .into_iter()
                .zip(self.output)
                .all(|(size, output)| (1..=output).contains(&size))
            && self.vectors == self.render
    }
}

struct Latency {
    api: XeLl,
    raw: usize,
    first_frame: OnceLock<u32>,
}

impl Latency {
    fn create(device: &ID3D12Device, folder: &Path) -> Result<Self, String> {
        let api = XeLl::load(&folder.join("libxell.dll"))?;
        let mut handle = null_mut();
        // SAFETY: the device is live and the context is returned to this owner.
        sdk(
            unsafe { (api.create)(device.as_raw(), &mut handle) },
            "xellD3D12CreateContext",
        )?;
        if handle.is_null() {
            return Err("XeLL returned an empty context".into());
        }
        let this = Self {
            api,
            raw: handle as usize,
            first_frame: OnceLock::new(),
        };
        let params = SleepParams {
            minimum_interval_us: 0,
            flags: 1,
        };
        // SAFETY: the live context and the two DWORDs of xell_sleep_params_t.
        sdk(
            unsafe { (this.api.set_sleep)(handle, &params) },
            "xellSetSleepMode",
        )?;
        Ok(this)
    }

    fn owns(&self, frame: u32) -> bool {
        self.first_frame.get().is_some_and(|&first| frame >= first)
    }
}

impl Drop for Latency {
    fn drop(&mut self) {
        // SAFETY: this is the last Arc that held the XeLL context and library.
        unsafe { (self.api.destroy)(self.raw as *mut c_void) };
    }
}

pub(crate) fn sleep(frame: u64) -> i32 {
    let Ok(frame) = u32::try_from(frame) else {
        return -4;
    };
    let Some(latency) = LATENCY.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return -8;
    };
    // SAFETY: Arc keeps the context alive while the driver sleeps.
    let result = unsafe { (latency.api.sleep)(latency.raw as *mut c_void, frame) };
    if result == 0 {
        let _ = latency.first_frame.set(frame);
    }
    result
}

pub(crate) fn marker(frame: u64, kind: u32) -> i32 {
    let Ok(frame) = u32::try_from(frame) else {
        return 0;
    };
    let Some(latency) = LATENCY
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .filter(|ctx| ctx.owns(frame))
    else {
        return 0;
    };
    // SAFETY: the shared context supports calls from simulation and presentation threads.
    unsafe { (latency.api.marker)(latency.raw as *mut c_void, frame, kind) }
}

/// Accessed under the presenter's mutex. The legacy submission pacer is idle
/// throughout this backend's run.
pub(crate) struct Chain {
    api: XeFg,
    raw: usize,
    latency: Arc<Latency>,
    flags: InputFlags,
    enabled: bool,
    pending: Option<(u32, Geometry)>,
    previous: Option<(Geometry, Instant)>,
    said_failure: Option<(&'static str, i32)>,
}

pub(crate) fn create_swap_chain(
    device: &ID3D12Device,
    queue: &ID3D12CommandQueue,
    factory: &IDXGIFactory2,
    window: HWND,
    desc: &DXGI_SWAP_CHAIN_DESC1,
    flags: InputFlags,
) -> Result<(IDXGISwapChain3, Chain), String> {
    if !supports_format(desc.Format) {
        return Err(format!(
            "XeFG does not support swap-chain format {}",
            desc.Format.0
        ));
    }
    let folder = crate::xess::runtime_folder()?;
    let latency = Arc::new(Latency::create(device, &folder)?);
    let api = XeFg::load(&folder.join("libxess_fg.dll"))?;
    let mut handle = null_mut();
    // SAFETY: the native Direct3D device and a context output pointer.
    sdk(
        unsafe { (api.create)(device.as_raw(), &mut handle) },
        "xefgSwapChainD3D12CreateContext",
    )?;
    if handle.is_null() {
        return Err("XeFG returned an empty context".into());
    }
    let chain = Chain {
        api,
        raw: handle as usize,
        latency,
        flags,
        enabled: false,
        pending: None,
        previous: None,
        said_failure: None,
    };
    let logging_level = if std::env::var_os("LARP_D3D12_DEBUG").is_some() || cfg!(test) {
        LOG_WARNING
    } else {
        LOG_ERROR
    };
    // SAFETY: the SDK may call this static callback until the context is destroyed.
    let result = unsafe { (chain.api.logging)(handle, logging_level, log_sdk, null_mut()) };
    if result != 0 {
        tracing::warn!(result, "XeFG: SDK logging could not be registered");
    }
    let mut properties = Properties::default();
    let mut proxy = null_mut();
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        BufferCount: buffers(),
        ..*desc
    };
    let init = Init {
        flags: flags.sdk(),
        max_interpolated_frames: 1,
        creation_node_mask: 1,
        visible_node_mask: 1,
        ui_mode: UI_MODE_NONE,
        ..Init::default()
    };
    // SAFETY: the context owns the initialized XeLL context while the proxy is
    // live. The factory, descriptor, native direct queue and window are valid.
    unsafe {
        sdk(
            (chain.api.bind_latency)(handle, chain.latency.raw as *mut c_void),
            "xefgSwapChainSetLatencyReduction",
        )?;
        sdk(
            (chain.api.properties)(handle, &mut properties),
            "xefgSwapChainGetProperties",
        )?;
        if properties.max_supported_interpolations == 0 {
            return Err("XeFG reports no frame interpolation support".into());
        }
        sdk(
            (chain.api.init)(
                handle,
                window,
                &desc,
                std::ptr::null(),
                queue.as_raw(),
                factory.as_raw(),
                &init,
            ),
            "xefgSwapChainD3D12InitFromSwapChainDesc",
        )?;
        sdk(
            (chain.api.swap_chain)(handle, &IDXGISwapChain3::IID, &mut proxy),
            "xefgSwapChainD3D12GetSwapChainPtr",
        )?;
    }
    if proxy.is_null() {
        return Err("XeFG returned an empty DXGI swap chain".into());
    }
    // SAFETY: the SDK returned the requested COM interface with a reference.
    let proxy = unsafe { IDXGISwapChain3::from_raw(proxy) };
    *LATENCY.lock().unwrap_or_else(|e| e.into_inner()) = Some(chain.latency.clone());
    LIVE.store(true, std::sync::atomic::Ordering::Release);
    tracing::info!(
        ?flags,
        width = desc.Width,
        height = desc.Height,
        "XeFG: Intel DXGI swap chain and XeLL ready (2x maximum)"
    );
    Ok((proxy, chain))
}

unsafe extern "C" fn log_sdk(message: *const c_char, level: i32, _: *mut c_void) {
    if message.is_null() {
        return;
    }
    // SAFETY: the SDK provides a NUL-terminated message valid for the call.
    let message = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    if level >= LOG_WARNING {
        tracing::warn!(%message, "XeFG SDK");
    }
}

impl Chain {
    fn handle(&self) -> *mut c_void {
        self.raw as *mut c_void
    }

    pub(crate) fn flags(&self) -> InputFlags {
        self.flags
    }

    fn accepted(&mut self, operation: &'static str, code: i32) -> bool {
        if code != 0 && self.said_failure != Some((operation, code)) {
            tracing::warn!(operation, code, "XeFG: SDK reported a frame status");
            self.said_failure = Some((operation, code));
        }
        code >= 0
    }

    fn enable(&mut self, enabled: bool) -> bool {
        if self.enabled == enabled {
            return true;
        }
        // SAFETY: serialized access to a live swap-chain context.
        let result = unsafe { (self.api.enable)(self.handle(), u32::from(enabled)) };
        if self.accepted("xefgSwapChainSetEnabled", result) {
            self.enabled = enabled;
            true
        } else {
            false
        }
    }

    /// XeFG records the input copies onto the present's direct command list.
    /// The caller holds the source textures until that list is retired.
    pub(crate) fn record_frame(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        frame_id: u64,
        frame: Option<Frame<'_>>,
        output: [u32; 2],
        picture: [u32; 4],
    ) {
        self.pending = None;
        let (Some(frame), Ok(id)) = (frame, u32::try_from(frame_id)) else {
            return;
        };
        if !self.latency.owns(id) {
            return;
        }
        let Some(geometry) = frame
            .geometry(output, picture)
            .filter(|_| self.flags == frame.flags)
        else {
            REJECTED.store(true, Relaxed);
            return;
        };
        let previous = self.previous.filter(|&(earlier, _)| earlier == geometry);
        let constants = Constants {
            view: frame.view,
            projection: frame.projection,
            jitter: frame.jitter,
            motion_scale: frame.vectors_scale,
            reset_history: u32::from(frame.reset || previous.is_none()),
            frame_ms: previous.map_or(0.0, |(_, last)| last.elapsed().as_secs_f32() * 1_000.0),
        };
        if !self.enable(true) {
            REJECTED.store(true, Relaxed);
            return;
        }
        let resources = [
            Resource::input(
                RES_DEPTH,
                frame.depth.as_raw(),
                frame.render,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0,
            ),
            Resource::input(
                RES_MOTION_VECTOR,
                frame.vectors.as_raw(),
                frame.vectors_size,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0,
            ),
            Resource::picture(picture),
        ];
        let handle = self.handle();
        // SAFETY: the SDK reads the constants during the call.
        let result = unsafe { (self.api.constants)(handle, id, &constants) };
        if !self.accepted("xefgSwapChainTagFrameConstants", result) {
            REJECTED.store(true, Relaxed);
            return;
        }
        for resource in resources {
            // SAFETY: tag records its copy onto this still-open native DIRECT list.
            let result = unsafe { (self.api.tag)(handle, list.as_raw(), id, &resource) };
            if !self.accepted("xefgSwapChainD3D12TagFrameResource", result) {
                REJECTED.store(true, Relaxed);
                return;
            }
        }
        self.pending = Some((id, geometry));
    }

    /// The tag list has been submitted to the native DIRECT queue.
    pub(crate) fn before_present(&mut self) {
        self.previous = None;
        TAGGED.store(false, Relaxed);
        let pending = self.pending.take();
        let Some((id, geometry)) = pending else {
            self.enable(false);
            return;
        };
        if self.enable(true) {
            // SAFETY: this ID is the one tagged for the next proxy Present.
            let result = unsafe { (self.api.present_id)(self.handle(), id) };
            if self.accepted("xefgSwapChainSetPresentId", result) {
                self.previous = Some((geometry, Instant::now()));
                TAGGED.store(true, Relaxed);
                return;
            }
        }
        REJECTED.store(true, Relaxed);
        self.enable(false);
    }

    /// The SDK's count for this present, when it supplied a status.
    pub(crate) fn after_present(&mut self, succeeded: bool) -> Option<u32> {
        let mut present = PresentStatus::default();
        // SAFETY: query the last present under the same lock as the proxy call.
        let code = succeeded.then(|| unsafe { (self.api.status)(self.handle(), &mut present) });
        if !code.is_some_and(|code| code >= 0 && code != WARNING_MISSING_PRESENT_STATUS) {
            SHOWN.store(1, Relaxed);
            SDK_RESULT.store(code.unwrap_or(0), Relaxed);
            PRESENT_ENABLED.store(false, Relaxed);
            self.previous = None;
            if let Some(code) = code.filter(|&code| code < 0) {
                self.accepted("xefgSwapChainGetLastPresentStatus", code);
            }
            return None;
        }
        SHOWN.store(present.frames.max(1), Relaxed);
        SDK_RESULT.store(present.result, Relaxed);
        PRESENT_ENABLED.store(present.enabled != 0, Relaxed);
        PRESENTS.fetch_add(1, Relaxed);
        GENERATED.fetch_add(u64::from(present.frames.saturating_sub(1)), Relaxed);
        if present.enabled != 0 && present.frames > 1 {
            static FIRST: OnceLock<()> = OnceLock::new();
            FIRST.get_or_init(|| {
                tracing::info!(
                    frames = present.frames,
                    "XeFG: SDK reported an interpolated frame presented"
                )
            });
        }
        if present.result < 0 {
            self.accepted("XeFG interpolation", present.result);
            self.previous = None;
        }
        Some(present.frames)
    }

    /// Stop interpolation before draining the graphics queue for a proxy change.
    pub(crate) fn pause(&mut self) -> Result<(), String> {
        self.pending = None;
        self.previous = None;
        TAGGED.store(false, Relaxed);
        PRESENT_ENABLED.store(false, Relaxed);
        SHOWN.store(1, Relaxed);
        if !self.enable(false) {
            return Err("XeFG could not pause for a swap-chain change".into());
        }
        Ok(())
    }
}

pub(crate) fn wait_fence(fence: &ID3D12Fence) -> Result<(), String> {
    let limit = Instant::now() + SWAP_CHAIN_WAIT;
    loop {
        // SAFETY: the new fence stays alive throughout the wait.
        match unsafe { fence.GetCompletedValue() } {
            u64::MAX => {
                return Err("D3D12 device was removed before the XeFG swap-chain change".into());
            }
            1.. => return Ok(()),
            _ if Instant::now() >= limit => {
                return Err(
                    "XeFG graphics queue did not settle before the swap-chain change".into(),
                );
            }
            _ => std::thread::sleep(Duration::from_millis(1)),
        }
    }
}

impl Drop for Chain {
    fn drop(&mut self) {
        let mut slot = LATENCY.lock().unwrap_or_else(|e| e.into_inner());
        if slot
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, &self.latency))
        {
            LIVE.store(false, std::sync::atomic::Ordering::Release);
            *slot = None;
        }
        drop(slot);
        // SAFETY: the presenter released its proxy reference before this owner.
        let result = unsafe { (self.api.destroy)(self.handle()) };
        if result != 0 {
            tracing::warn!(result, "XeFG: swap-chain context destruction failed");
        }
    }
}

fn fits(resource: &ID3D12Resource, size: [u32; 2]) -> bool {
    // SAFETY: querying the descriptor of a held resource.
    let desc = unsafe { resource.GetDesc() };
    desc.Width >= u64::from(size[0]) && desc.Height >= size[1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xe_fg_only_tags_extents_that_fit_the_picture() {
        let geometry = Geometry {
            render: [1280, 720],
            vectors: [1280, 720],
            output: [1920, 1080],
            picture: [100, 0, 1720, 1080],
        };
        assert!(geometry.valid());
        assert!(
            !Geometry {
                vectors: geometry.output,
                ..geometry
            }
            .valid()
        );
        assert!(
            Geometry {
                render: geometry.output,
                vectors: geometry.output,
                ..geometry
            }
            .valid()
        );
        assert!(
            !Geometry {
                picture: [100, 0, 1920, 1080],
                ..geometry
            }
            .valid()
        );
        assert!(
            !Geometry {
                vectors: [1377, 719],
                ..geometry
            }
            .valid()
        );
        assert!(
            !Geometry {
                render: [0, 0],
                ..geometry
            }
            .valid()
        );
    }

    #[test]
    fn uses_sync_interval_one_when_tearing_is_unavailable() {
        assert_eq!(present_parameters(false), (1, DXGI_PRESENT(0)));
        assert_eq!(present_parameters(true), (0, DXGI_PRESENT_ALLOW_TEARING));
    }

    #[test]
    fn uses_the_supplied_depth_and_motion_vector_conventions() {
        let flags = |depth_inverted, vectors_jittered| {
            InputFlags {
                depth_inverted,
                vectors_jittered,
            }
            .sdk()
        };
        assert_eq!(flags(false, false), 0);
        assert_eq!(flags(true, false), INIT_INVERTED_DEPTH);
        assert_eq!(flags(false, true), INIT_JITTERED_MV);
        assert_eq!(flags(true, true), INIT_INVERTED_DEPTH | INIT_JITTERED_MV);
    }
}
