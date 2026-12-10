//! Host textures for the textures the title places, cut from heaps that
//! stay.
//!
//! A committed texture is an allocation of the graphics kernel's on
//! Microsoft's runtime, and the title places textures by the thousand a
//! second while it streams: a capture of a drive had 171,774 of them in
//! 150 s at 0.31 ms each on the title's render thread, 72% of the time of
//! its long frames. A texture placed in a heap that
//! is there already asks the kernel for nothing.
//!
//! The heaps and their pieces are D3D12 Memory Allocator's (`d3d12ma/`,
//! built by `build.rs`), behind the functions here: heaps of [`BLOCK`]
//! bytes in two pools of the layer's, by what they may hold
//! (`d3d12ma/shim.cpp` has why the pools are the layer's and their heaps of
//! one size), and a piece taken back when the host destroys the texture
//! placed in it (the piece is the texture's private data).
//!
//! Whether a heap may be made for a texture is the budget's word
//! (`crate::cardmem::may_grow`): while the card's use with one more heap is
//! at or under the target, it may; from there a texture takes free space of
//! the heaps there are, which `crate::mips` holds free by dropping kept
//! textures. A texture that finds no room there has a heap made all the
//! same, counted: it is one the title shows. A texture larger than a heap
//! has a heap of its own, counted.
//!
//! A texture that takes 128 KiB or less at the default 64 KiB is placed
//! on 4 KiB instead where the host allows it and it then takes less
//! (`d3d12ma/shim.cpp` `on_4k`): the title streams tens of thousands of
//! textures smaller than 64 KiB, and at the default each takes that. They
//! have heaps of their own, so that their coming and going leaves the
//! larger textures' heaps whole spaces.
//! Counted with the budget's line (`crate::cardmem`).
//!
//! The layer lets a texture go only once the submissions that name
//! it have finished, so a piece is not taken again while the card may use
//! it. A piece holds what the texture before it held: the levels a
//! placement shows are uploaded before they are read
//! (`crate::texevents`).

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_DESC, D3D12_RESOURCE_STATES, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIFactory4};
use windows::core::{HRESULT, Interface};

/// Values match the shim's placement mode.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
enum Placement {
    PreferExisting = 0,
    AllowGrowth = 1,
    ExistingOnly = 2,
}

unsafe extern "C" {
    fn larp_d3d12ma_create(device: *mut c_void, adapter: *mut c_void, block: u64, heaps: *mut *mut c_void) -> HRESULT;
    fn larp_d3d12ma_texture(
        heaps: *mut c_void,
        device: *mut c_void,
        desc: *const D3D12_RESOURCE_DESC,
        state: i32,
        placement: Placement,
        texture: *mut *mut c_void,
        bytes: *mut u64,
        how: *mut u32,
        saved: *mut u64,
    ) -> HRESULT;
    fn larp_d3d12ma_bytes(heaps: *mut c_void, all: *mut u64, taken: *mut u64);
    fn larp_d3d12ma_blocks(heaps: *mut c_void, count: *mut u64, bytes: *mut u64);
}

/// The size of a heap of the pools': textures of up to this are cut from
/// such heaps (the allocator's own default size for its heaps).
pub(crate) const BLOCK: u64 = 64 << 20;

/// The allocator and its pools (the shim's `Heaps`), kept for the run.
struct Allocator(*mut c_void);
// SAFETY: D3D12 Memory Allocator's allocator is made for use from any
// thread (its own locks).
unsafe impl Send for Allocator {}
// SAFETY: as above.
unsafe impl Sync for Allocator {}

static ALLOCATOR: OnceLock<Option<Allocator>> = OnceLock::new();

fn allocator(host: &crate::host::Host) -> Option<&'static Allocator> {
    ALLOCATOR
        .get_or_init(|| {
            // SAFETY: plain queries and object creation; the allocator
            // holds the device and the adapter it is given.
            let made = unsafe {
                (|| -> windows::core::Result<Allocator> {
                    let adapter: IDXGIAdapter = CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))?
                        .EnumAdapterByLuid(host.device.GetAdapterLuid())?;
                    let mut allocator = std::ptr::null_mut();
                    larp_d3d12ma_create(host.device.as_raw(), adapter.as_raw(), BLOCK, &mut allocator).ok()?;
                    Ok(Allocator(allocator))
                })()
            };
            match made {
                Ok(allocator) => {
                    tracing::info!(
                        "placed textures: host textures cut from D3D12 Memory Allocator's heaps of {} MB in the \
                         layer's pools, a heap made while the card's budget allows",
                        BLOCK >> 20
                    );
                    Some(allocator)
                }
                Err(e) => {
                    tracing::error!(error = %e, "placed textures: no allocator for their host textures: none is made");
                    None
                }
            }
        })
        .as_ref()
}

/// A host texture of `desc` (the host's layout) in `state`, placed in a
/// piece of a heap of the allocator's (module comment: whether one may be
/// made for it). `None`, said once, if the allocator or the host refuses
/// it.
#[track_caller]
pub(crate) fn texture(
    host: &crate::host::Host,
    desc: *const D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> Option<ID3D12Resource> {
    let allocator = allocator(host)?;
    let placement = if crate::cardmem::may_grow(BLOCK) {
        Placement::AllowGrowth
    } else {
        Placement::PreferExisting
    };
    place(host, allocator, desc, state, placement)
}

/// A speculative texture must fit in an existing compatible heap. It does
/// not initialize the allocator or reserve growth against the card budget.
#[track_caller]
pub(crate) fn texture_in_existing_heap(
    host: &crate::host::Host,
    desc: *const D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> Option<ID3D12Resource> {
    let allocator = ALLOCATOR.get()?.as_ref()?;
    place(host, allocator, desc, state, Placement::ExistingOnly)
}

#[track_caller]
fn place(
    host: &crate::host::Host,
    allocator: &Allocator,
    desc: *const D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
    placement: Placement,
) -> Option<ID3D12Resource> {
    let mut texture = std::ptr::null_mut();
    let (mut bytes, mut how, mut saved) = (0u64, 0u32, 0u64);
    // SAFETY: the allocator and the device are live; `desc` is a whole
    // description the caller holds; the out pointers are ours.
    let made = unsafe {
        larp_d3d12ma_texture(
            allocator.0,
            host.device.as_raw(),
            desc,
            state.0,
            placement,
            &mut texture,
            &mut bytes,
            &mut how,
            &mut saved,
        )
    };
    if made.is_err() || texture.is_null() {
        if placement == Placement::ExistingOnly {
            // A normal speculative refusal; leave the authoritative error log
            // available if that path eventually fails as well.
            return None;
        }
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::error!(
                error = %windows::core::Error::from(made),
                bytes,
                "placed textures: a host texture could not be placed in a heap: none is made (said once)"
            );
        });
        return None;
    }
    match how & 3 {
        1 => crate::cardmem::add(crate::cardmem::PAST_TARGET, 1),
        2 => crate::cardmem::add(crate::cardmem::OWN_HEAP, 1),
        _ => {}
    }
    crate::cardmem::add(crate::cardmem::PLACED, 1);
    if how & 4 != 0 {
        crate::cardmem::add(crate::cardmem::PLACED_SMALL, 1);
        crate::cardmem::add(crate::cardmem::PLACED_SMALL_SAVED, saved);
    }
    crate::made::at("texture placed in a heap", bytes);
    // SAFETY: a reference the call gave us.
    Some(unsafe { ID3D12Resource::from_raw(texture) })
}

/// The bytes of the heaps on the card and, of them, those in pieces taken
/// (the allocator's own counts); `None` before the first texture. A piece
/// given back is free space of its heap, for the next texture: the heap
/// itself goes back to the system only when it is empty, so letting
/// textures go lowers the second figure and, as a rule, not the card's
/// memory in use.
pub(crate) fn bytes() -> Option<[u64; 2]> {
    let allocator = ALLOCATOR.get()?.as_ref()?;
    let (mut heaps, mut taken) = (0u64, 0u64);
    // SAFETY: the allocator is live for the run; the out pointers are ours.
    unsafe { larp_d3d12ma_bytes(allocator.0, &mut heaps, &mut taken) };
    Some([heaps, taken])
}

/// The pools' heaps, their count and bytes, and the bytes of all the
/// allocator's heaps (the rest are heaps of one texture); `None` before
/// the first texture. A pass over the heaps: for a line, not a frame.
pub(crate) fn blocks() -> Option<[u64; 3]> {
    let allocator = ALLOCATOR.get()?.as_ref()?;
    let (mut count, mut pooled, mut all, mut taken) = (0u64, 0u64, 0u64, 0u64);
    // SAFETY: the allocator is live for the run; the out pointers are ours.
    unsafe {
        larp_d3d12ma_blocks(allocator.0, &mut count, &mut pooled);
        larp_d3d12ma_bytes(allocator.0, &mut all, &mut taken);
    }
    Some([count, pooled, all])
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Direct3D12::{
        D3D12CreateDevice, D3D12GetDebugInterface, D3D12_INFO_QUEUE_FILTER, D3D12_INFO_QUEUE_FILTER_DESC,
        D3D12_MESSAGE_SEVERITY_CORRUPTION, D3D12_MESSAGE_SEVERITY_ERROR, D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        D3D12_RESOURCE_STATE_COPY_DEST, D3D12_TEXTURE_LAYOUT_UNKNOWN, ID3D12Debug, ID3D12Device, ID3D12InfoQueue,
    };
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
    use windows::Win32::Graphics::Dxgi::{DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, IDXGIAdapter1, IDXGIFactory6};

    #[derive(Debug, Default, PartialEq, Eq)]
    struct Counts {
        blocks: u64,
        pooled: u64,
        all: u64,
        taken: u64,
    }

    #[test]
    #[ignore = "requires D3D12 and its own process for the allocator"]
    fn strict_placement_reuses_but_never_grows_texture_heaps() {
        const TEST_BLOCK: u64 = 1 << 20;
        let debug = std::env::var_os("LARP_D3D12_DEBUG").is_some();
        // SAFETY: all interface outputs are initialized here and kept live for their use.
        unsafe {
            if debug {
                let mut layer: Option<ID3D12Debug> = None;
                D3D12GetDebugInterface(&mut layer).expect("D3D12 Debug Layer from Graphics Tools");
                layer.unwrap().EnableDebugLayer();
            }
            let factory = CreateDXGIFactory2::<IDXGIFactory6>(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
            let adapter = factory
                .EnumAdapterByGpuPreference::<IDXGIAdapter1>(0, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE)
                .expect("D3D12 adapter");
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).unwrap();
            let device = device.unwrap();
            let desc = adapter.GetDesc1().unwrap();
            let luid = device.GetAdapterLuid();
            assert_eq!((luid.HighPart, luid.LowPart), (desc.AdapterLuid.HighPart, desc.AdapterLuid.LowPart));
            let end = desc.Description.iter().position(|&word| word == 0).unwrap_or(desc.Description.len());
            println!("D3D12 adapter: {} ({:#06x})", String::from_utf16_lossy(&desc.Description[..end]), desc.VendorId);

            let queue = if debug {
                let queue = device.cast::<ID3D12InfoQueue>().expect("active D3D12 Debug Layer");
                let mut severities = [D3D12_MESSAGE_SEVERITY_CORRUPTION, D3D12_MESSAGE_SEVERITY_ERROR];
                queue.ClearStoredMessages();
                queue.PushStorageFilter(&D3D12_INFO_QUEUE_FILTER {
                    AllowList: D3D12_INFO_QUEUE_FILTER_DESC {
                        NumSeverities: severities.len() as u32,
                        pSeverityList: severities.as_mut_ptr(),
                        ..Default::default()
                    },
                    ..Default::default()
                }).unwrap();
                Some(queue)
            } else {
                None
            };

            // The shim's pools live for the process, as they do in the runtime.
            let mut heaps = std::ptr::null_mut();
            larp_d3d12ma_create(device.as_raw(), adapter.as_raw(), TEST_BLOCK, &mut heaps).ok().unwrap();
            assert!(!heaps.is_null());
            let counts = || {
                let mut result = Counts::default();
                larp_d3d12ma_blocks(heaps, &mut result.blocks, &mut result.pooled);
                larp_d3d12ma_bytes(heaps, &mut result.all, &mut result.taken);
                result
            };
            let allocate = |size, placement| {
                let desc = D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Width: size,
                    Height: size as u32,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
                    ..Default::default()
                };
                let mut resource = std::ptr::null_mut();
                let (mut bytes, mut how, mut saved) = (0, 0, 0);
                let status = larp_d3d12ma_texture(
                    heaps, device.as_raw(), &desc, D3D12_RESOURCE_STATE_COPY_DEST.0, placement,
                    &mut resource, &mut bytes, &mut how, &mut saved,
                );
                (status, (!resource.is_null()).then(|| ID3D12Resource::from_raw(resource)), how & 3, bytes)
            };

            let empty = counts();
            assert_eq!(empty, Counts::default());
            let (status, refused, _, _) = allocate(64, Placement::ExistingOnly);
            assert_eq!(status, HRESULT(crate::object::E_OUTOFMEMORY));
            assert!(refused.is_none());
            assert_eq!(counts(), empty);

            let (status, normal, how, bytes) = allocate(64, Placement::PreferExisting);
            status.ok().unwrap();
            let normal = normal.unwrap();
            assert_eq!(how, 1);
            let grown = counts();
            assert_eq!(grown, Counts { blocks: 1, pooled: TEST_BLOCK, all: TEST_BLOCK, taken: bytes });

            let (status, reused, how, reused_bytes) = allocate(64, Placement::ExistingOnly);
            status.ok().unwrap();
            let reused = reused.unwrap();
            assert_eq!(how, 0);
            let filled = counts();
            assert_eq!(filled, Counts { taken: bytes + reused_bytes, ..grown });

            let (status, refused, _, large_bytes) = allocate(1024, Placement::ExistingOnly);
            assert!(large_bytes > TEST_BLOCK);
            assert_eq!(status, HRESULT(crate::object::E_OUTOFMEMORY));
            assert!(refused.is_none());
            assert_eq!(counts(), filled);

            let (status, large, how, bytes) = allocate(1024, Placement::PreferExisting);
            status.ok().unwrap();
            let large = large.unwrap();
            assert_eq!(how, 2);
            assert_eq!(counts(), Counts { all: filled.all + bytes, taken: filled.taken + bytes, ..filled });
            drop((large, reused, normal));
            device.GetDeviceRemovedReason().unwrap();
            if let Some(queue) = queue {
                assert_eq!(queue.GetNumStoredMessages(), 0, "D3D12 Error/Corruption messages");
                queue.PopStorageFilter();
            }
        }
    }
}
