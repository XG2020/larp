use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HWND, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{Interface, w};

use super::{Chain, Frame, InputFlags, SDK_RESULT, TAGGED, create_swap_chain, live, marker, sleep};
use crate::host::{on_wine, transition};

const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const IDENTITY: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];
const REVERSED_PROJECTION: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
    [0.0, 0.0, 0.1, 0.0],
];

struct HiddenWindow(HWND);

impl Drop for HiddenWindow {
    fn drop(&mut self) {
        // SAFETY: this test thread owns the hidden window.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

struct Inputs {
    depth: ID3D12Resource,
    motion: ID3D12Resource,
    size: [u32; 2],
}

struct Sample {
    shown: Option<u32>,
    result: i32,
    elapsed: Duration,
    xell_sleep: Duration,
}

impl Sample {
    fn presented(&self, frames: u32) -> bool {
        (self.shown, self.result) == (Some(frames), 0)
    }
}

struct Probe {
    // Fields drop in declaration order. Release the proxy before the SDK.
    swap_chain: IDXGISwapChain3,
    chain: Chain,
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    rtv: ID3D12DescriptorHeap,
    _window: HiddenWindow,
    frame: u64,
    tearing: bool,
}

impl Probe {
    fn new([width, height]: [u32; 2], tearing: bool) -> Self {
        // SAFETY: D3D12 and DXGI device creation receive live descriptors and
        // outputs. The test creates its own window without WS_VISIBLE.
        unsafe {
            let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
            let adapter = (0..)
                .map_while(|index| factory.EnumAdapters1(index).ok())
                .find(|adapter| adapter.GetDesc1().is_ok_and(|desc| desc.VendorId == 0x10de))
                .expect("a native NVIDIA adapter");
            let description = String::from_utf16_lossy(&adapter.GetDesc1().unwrap().Description);
            eprintln!("XeFG test adapter: {}", description.trim_end_matches('\0'));

            let mut device = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).unwrap();
            let device: ID3D12Device = device.unwrap();
            let queue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                    ..Default::default()
                })
                .unwrap();
            let rtv = heap(&device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
            let window = HiddenWindow(
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    w!("STATIC"),
                    w!("XeFG hardware test"),
                    WS_POPUP,
                    0,
                    0,
                    width as i32,
                    height as i32,
                    None,
                    None,
                    None,
                    None,
                )
                .expect("a hidden test window"),
            );
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: FORMAT,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: super::buffers(),
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                Flags: swap_flags(tearing).0 as u32,
                ..Default::default()
            };
            let (swap_chain, chain) = create_swap_chain(
                &device,
                &queue,
                &factory,
                window.0,
                &desc,
                InputFlags::default(),
            )
            .expect("XeFG proxy from the SDK in LARP_XESS_PATH");
            Self {
                swap_chain,
                chain,
                device,
                queue,
                rtv,
                _window: window,
                frame: 0,
                tearing,
            }
        }
    }

    fn inputs(&self, size: [u32; 2]) -> Inputs {
        let depth = texture(
            &self.device,
            size,
            DXGI_FORMAT_R32_TYPELESS,
            D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
            D3D12_RESOURCE_STATE_DEPTH_WRITE,
        );
        let motion = texture(
            &self.device,
            size,
            DXGI_FORMAT_R16G16_FLOAT,
            D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
        );
        let dsv = heap(&self.device, D3D12_DESCRIPTOR_HEAP_TYPE_DSV);
        let (_allocator, list) = command_list(&self.device);
        // SAFETY: descriptors and textures outlive the list's GPU execution.
        unsafe {
            let depth_desc = D3D12_DEPTH_STENCIL_VIEW_DESC {
                Format: DXGI_FORMAT_D32_FLOAT,
                ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            let depth_view = dsv.GetCPUDescriptorHandleForHeapStart();
            let motion_view = self.rtv.GetCPUDescriptorHandleForHeapStart();
            self.device
                .CreateDepthStencilView(&depth, Some(&depth_desc), depth_view);
            self.device
                .CreateRenderTargetView(&motion, None, motion_view);
            list.ClearDepthStencilView(depth_view, D3D12_CLEAR_FLAG_DEPTH, 0.5, 0, None);
            list.ClearRenderTargetView(motion_view, &[0.0; 4], None);
            list.ResourceBarrier(&[
                transition(
                    &depth,
                    D3D12_RESOURCE_STATE_DEPTH_WRITE,
                    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                ),
                transition(
                    &motion,
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                ),
            ]);
        }
        submit(&self.queue, &list);
        wait(&self.device, &self.queue);
        Inputs {
            depth,
            motion,
            size,
        }
    }

    fn present(&mut self, inputs: &Inputs, enabled: bool) -> Sample {
        let start = Instant::now();
        self.frame += 1;
        std::thread::sleep(Duration::from_millis(22));
        let id = self.frame;
        let sleeping = Instant::now();
        assert_eq!(sleep(id), 0, "XeLL sleep for frame {id}");
        let xell_sleep = sleeping.elapsed();
        for kind in 0..=2 {
            assert_eq!(marker(id, kind), 0, "XeLL marker {kind} for frame {id}");
        }

        let (_allocator, list) = command_list(&self.device);
        // SAFETY: the proxy and its back buffer stay alive until the queue
        // fence below completes. The list returns the buffer to PRESENT.
        let back: ID3D12Resource = unsafe {
            let back = self
                .swap_chain
                .GetBuffer(self.swap_chain.GetCurrentBackBufferIndex())
                .unwrap();
            let view = self.rtv.GetCPUDescriptorHandleForHeapStart();
            self.device.CreateRenderTargetView(&back, None, view);
            list.ResourceBarrier(&[transition(
                &back,
                D3D12_RESOURCE_STATE_PRESENT,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
            )]);
            let red = (id % 12) as f32 / 12.0;
            list.ClearRenderTargetView(view, &[red, 0.25, 0.5, 1.0], None);
            list.ResourceBarrier(&[transition(
                &back,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
                D3D12_RESOURCE_STATE_PRESENT,
            )]);
            back
        };
        let [width, height] = inputs.size;
        let frame = enabled.then_some(Frame {
            depth: &inputs.depth,
            vectors: &inputs.motion,
            render: inputs.size,
            vectors_size: inputs.size,
            view: IDENTITY,
            projection: REVERSED_PROJECTION,
            jitter: [0.0; 2],
            vectors_scale: [1.0; 2],
            flags: InputFlags::default(),
            reset: false,
        });
        self.chain
            .record_frame(&list, id, frame, inputs.size, [0, 0, width, height]);
        submit(&self.queue, &list);
        self.chain.before_present();
        let markers = [marker(id, 3), marker(id, 4)];
        // SAFETY: the frame was submitted to the same direct queue as the proxy.
        let (interval, flags) = super::present_parameters(self.tearing);
        let presented = unsafe { self.swap_chain.Present(interval, flags) };
        let present_end = marker(id, 5);
        let shown = self.chain.after_present(presented.0 == 0);
        wait(&self.device, &self.queue);
        drop(back);
        presented.ok().expect("a successful proxy Present");
        assert_eq!(
            markers,
            [0, 0],
            "XeLL submit/present markers for frame {id}"
        );
        assert_eq!(present_end, 0, "XeLL present end for frame {id}");
        assert_eq!(
            TAGGED.load(Relaxed),
            enabled,
            "XeFG tags for frame {id}: {:?}",
            self.chain.said_failure
        );
        Sample {
            shown,
            result: SDK_RESULT.load(Relaxed),
            elapsed: start.elapsed(),
            xell_sleep,
        }
    }

    fn resize(&mut self, [width, height]: [u32; 2]) {
        self.drain();
        // SAFETY: all per-frame buffer references were released after the
        // queue completed. Resize preserves the flip-chain format and flags.
        unsafe {
            self.swap_chain
                .ResizeBuffers(
                    super::buffers(),
                    width,
                    height,
                    FORMAT,
                    swap_flags(self.tearing),
                )
                .expect("resize the Intel proxy");
        }
    }

    fn drain(&mut self) {
        self.chain.pause().expect("pause before draining the proxy");
        // SAFETY: the fresh fence and the queue use the same D3D12 device.
        unsafe {
            let fence: ID3D12Fence = self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            self.queue.Signal(&fence, 1).unwrap();
            super::wait_fence(&fence).unwrap();
        }
    }
}

fn swap_flags(tearing: bool) -> DXGI_SWAP_CHAIN_FLAG {
    if tearing {
        DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING
    } else {
        DXGI_SWAP_CHAIN_FLAG(0)
    }
}

fn enable_diagnostics() {
    // SAFETY: diagnostic options are set once, before making any test device.
    unsafe {
        if std::env::var_os("LARP_D3D12_DEBUG").is_some() {
            let mut debug: Option<ID3D12Debug> = None;
            D3D12GetDebugInterface(&mut debug).expect("D3D12 Debug Layer requested");
            debug.unwrap().EnableDebugLayer();
            eprintln!("D3D12 Debug Layer enabled");
        }
        if std::env::var_os("LARP_D3D12_DRED").is_some() {
            let mut dred: Option<ID3D12DeviceRemovedExtendedDataSettings> = None;
            D3D12GetDebugInterface(&mut dred).expect("DRED requested");
            let dred = dred.unwrap();
            dred.SetAutoBreadcrumbsEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
            dred.SetPageFaultEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
            eprintln!("DRED enabled");
        }
    }
}

fn assert_no_debug_errors(device: &ID3D12Device) {
    if std::env::var_os("LARP_D3D12_DEBUG").is_none() {
        return;
    }
    let queue: ID3D12InfoQueue = device.cast().unwrap();
    let mut errors = Vec::new();
    // SAFETY: `GetMessage` fills a suitably aligned buffer whose size it reports.
    unsafe {
        for i in 0..queue.GetNumStoredMessages() {
            let mut bytes = 0;
            queue.GetMessage(i, None, &mut bytes).unwrap();
            let mut info = vec![0usize; bytes.div_ceil(size_of::<usize>())];
            let message = info.as_mut_ptr().cast::<D3D12_MESSAGE>();
            queue.GetMessage(i, Some(message), &mut bytes).unwrap();
            let message = &*message;
            if matches!(
                message.Severity,
                D3D12_MESSAGE_SEVERITY_CORRUPTION | D3D12_MESSAGE_SEVERITY_ERROR
            ) {
                errors.push(
                    std::ffi::CStr::from_ptr(message.pDescription.cast())
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }
    assert!(errors.is_empty(), "D3D12 Debug Layer errors: {errors:?}");
    eprintln!("D3D12 Debug Layer reported no errors");
}

fn percentile_ms(samples: &[Sample]) -> [f64; 3] {
    let mut durations = samples
        .iter()
        .map(|sample| sample.elapsed)
        .collect::<Vec<_>>();
    durations.sort_unstable();
    [50, 95, 99].map(|p| durations[(p * durations.len()).div_ceil(100) - 1].as_secs_f64() * 1_000.0)
}

fn texture(
    device: &ID3D12Device,
    [width, height]: [u32; 2],
    format: DXGI_FORMAT,
    flags: D3D12_RESOURCE_FLAGS,
    state: D3D12_RESOURCE_STATES,
) -> ID3D12Resource {
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        CreationNodeMask: 1,
        VisibleNodeMask: 1,
        ..Default::default()
    };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(width),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Flags: flags,
        ..Default::default()
    };
    let mut resource = None;
    // SAFETY: the descriptors and resource output live through the call.
    unsafe {
        device
            .CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                state,
                None,
                &mut resource,
            )
            .expect("a committed test texture");
    }
    resource.unwrap()
}

fn heap(device: &ID3D12Device, kind: D3D12_DESCRIPTOR_HEAP_TYPE) -> ID3D12DescriptorHeap {
    // SAFETY: a CPU-only descriptor heap for one render-target or depth view.
    unsafe {
        device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: 1,
                ..Default::default()
            })
            .unwrap()
    }
}

fn command_list(device: &ID3D12Device) -> (ID3D12CommandAllocator, ID3D12GraphicsCommandList) {
    // SAFETY: the direct allocator lives until the caller's queue wait completes.
    unsafe {
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let allocator = device.CreateCommandAllocator(kind).unwrap();
        let list = device.CreateCommandList(0, kind, &allocator, None).unwrap();
        (allocator, list)
    }
}

fn submit(queue: &ID3D12CommandQueue, list: &ID3D12GraphicsCommandList) {
    // SAFETY: the closed DIRECT list is submitted to its matching queue.
    unsafe {
        list.Close().unwrap();
        queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
    }
}

fn wait(device: &ID3D12Device, queue: &ID3D12CommandQueue) {
    // SAFETY: a process event and queue fence held through a bounded wait.
    unsafe {
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        let event = CreateEventW(None, false, false, None).unwrap();
        let waited = queue
            .Signal(&fence, 1)
            .and_then(|()| fence.SetEventOnCompletion(1, event))
            .map(|()| WaitForSingleObject(event, 10_000));
        CloseHandle(event).unwrap();
        assert_eq!(
            waited.unwrap(),
            WAIT_OBJECT_0,
            "test graphics queue completion"
        );
        device.GetDeviceRemovedReason().unwrap();
    }
}

#[test]
#[ignore = "requires native Windows NVIDIA D3D12 and the Intel SDK in LARP_XESS_PATH"]
fn native_nvidia_xefg_reports_interpolated_presents() {
    assert!(!on_wine());
    larp_core::logging::init();
    enable_diagnostics();
    for tearing in [true, false] {
        let mut probe = Probe::new([1280, 720], tearing);
        assert!(live());
        for size in [[1280, 720], [960, 540]] {
            if size != [1280, 720] {
                probe.resize(size);
            }
            let inputs = probe.inputs(size);
            let off = (0..24)
                .map(|_| probe.present(&inputs, false))
                .collect::<Vec<_>>();
            let on = (0..24)
                .map(|_| probe.present(&inputs, true))
                .collect::<Vec<_>>();
            let off_again = (0..4)
                .map(|_| probe.present(&inputs, false))
                .collect::<Vec<_>>();
            let doubled = on.iter().filter(|present| present.presented(2)).count();
            let sleep_ms = on
                .iter()
                .map(|sample| sample.xell_sleep.as_secs_f64() * 1_000.0)
                .sum::<f64>()
                / on.len() as f64;
            eprintln!(
                "{size:?}, tearing={tearing}: {doubled}/{} successful 2x presents, p50/p95/p99 off {:?} ms, on {:?} ms, XeLL sleep mean {sleep_ms:.3} ms",
                on.len(),
                percentile_ms(&off),
                percentile_ms(&on),
            );
            assert!(
                off.iter()
                    .chain(&off_again)
                    .all(|present| present.presented(1))
            );
            assert!(
                on.iter().all(|present| present.result >= 0),
                "SDK returned an error"
            );
            assert!(doubled >= 16, "expected repeated actual 2x presents");
        }
        probe.drain();
        let device = probe.device.clone();
        drop(probe);
        assert!(!live(), "XeLL markers stop after native teardown");
        assert_no_debug_errors(&device);
    }
}
