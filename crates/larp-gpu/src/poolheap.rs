//! The title's alias pool on the host: its resources' host copies share
//! memory where the title has them share physical pages.
//!
//! The title's render targets, the other textures its passes write and its
//! pass-lifetime buffers lie in one reservation, the alias pool, whose
//! address pages show few physical pages: resources whose passes do not
//! overlap are given the same pages.
//! A drive as a Series S had 1,739 MiB of addresses over 360 MiB of pages.
//! A host copy of memory of its own for each resource holds what the
//! addresses come to, not what the pages do: 1,072 MiB for the 530
//! resources used in one run, 1,645 for all 644.
//!
//! Here the pool's resources are placed in one heap, and two of them
//! overlap in it only if the title has them share a physical page. That
//! restriction is what makes the title's own records enough: the title
//! takes a resource into use by a barrier from the undefined layout, with
//! the discard flag or a clear behind it for a texture, and at that barrier
//! puts every resource that shares a page with it back to undefined
//! (`crate::barriers` passes them unchanged), which is what D3D12 asks of
//! resources that share memory. Two resources the title does not have
//! share get no such barriers between them, however far apart their passes
//! are, so they never overlap here. The title's pages cannot be followed
//! page by page: it gives a resource pages that are not next to each
//! other, and a placed resource is one range of its heap. So the layer
//! packs them itself under the restriction, which came to 387 MiB for
//! those 530 resources and 476 for the 644.
//! On native Windows NVIDIA, a page in common permits only the fraction
//! of each host copy backed by the same title bytes. Sharing a whole
//! target for a partly shared page produced coloured waterline edges.
//!
//! **The members** are the title's objects at addresses in the pool
//! ([`member`], at `crate::resource` `create_at_address`; [`gone`] at their
//! end). The title places the pool and creates every object of it before
//! any is used, at start-up and again at a frame reset, where it frees the
//! reservation and takes a new one.
//!
//! **The layout** of a reservation is made at the first host copy asked
//! for in it ([`texture`], [`buffer`]): each member's size and alignment
//! from the device, the physical pages under it from `larp_hle`
//! (`crate::regions::pool_pages`), the members packed largest first at the
//! lowest offset where everything they would overlap shares a page with
//! them, and a heap of what that comes to. A host whose heaps hold one kind
//! of resource gets a heap for targets, one for other textures and one for
//! buffers. A member made after the layout, or whose description is not
//! the one laid out, gets memory of its own as before (counted).
//!
//! A placed resource holds its heap (private data), so a layout whose
//! reservation the title freed is dropped here and its heap goes with the
//! last resource in it.
//!
//! Sharing is for a card that has no room for a host copy each
//! (`crate::cardmem::share_pool`); with room, nothing here is used.
//!
//! Lock order: [`STATE`] is taken under a texture's own lock
//! (`crate::resource` `hosted`); a buffer's copy asks for its place with no
//! lock of `crate::shadow`'s held. Under it only the reservations' lock
//! (`crate::regions`) is taken, and `larp_hle`'s table of pages is
//! asked without waiting for it. A place is fixed per member and nothing
//! is reserved by asking: a copy made and let go unused (another thread's
//! was stored first) leaves nothing behind.

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_FEATURE_D3D12_OPTIONS, D3D12_FEATURE_DATA_D3D12_OPTIONS, D3D12_HEAP_DESC, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES, D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES, D3D12_HEAP_FLAG_NONE,
    D3D12_HEAP_FLAGS, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_BUFFER,
    D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_HEAP_TIER_2,
    D3D12_RESIDENCY_PRIORITY_HIGH, ID3D12Device, ID3D12Device1, ID3D12Heap, ID3D12Pageable, ID3D12Resource,
};
use windows::core::Interface;

const PAGE: usize = 64 << 10;

/// A title object at an address of the pool.
struct Member {
    /// The object (several may be made at one address; the last is the
    /// member).
    object: usize,
    /// The end of its title memory.
    end: usize,
    /// Its host copy's description (a buffer's: its bytes on 64 KiB), and
    /// the formats a texture's host copy is made castable to
    /// (`crate::formatviews::casts_for`).
    desc: D3D12_RESOURCE_DESC,
    casts: Box<[u32]>,
}

/// Where a member's host copy lies.
struct Place {
    heap: usize,
    offset: u64,
    desc: D3D12_RESOURCE_DESC,
}

/// A reservation's layout.
struct Layout {
    range: (usize, usize),
    /// Which placement of the pool it is of
    /// (`crate::regions::pool_placements`).
    placement: u64,
    heaps: Vec<ID3D12Heap>,
    places: HashMap<usize, Place>,
}

#[derive(Default)]
struct State {
    /// By address.
    members: BTreeMap<usize, Member>,
    layouts: Vec<Layout>,
    /// Reservations (with their placement) no heap could be made for: not
    /// tried again.
    refused: Vec<(usize, usize, u64)>,
}
// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for State {}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

// Since the start.
const LAID_OUT: usize = 0;
const PLACED_TEXTURES: usize = 1;
const PLACED_BUFFERS: usize = 2;
/// A host copy asked for at a pool address that the layout does not have
/// (made after it), and one whose description is not the one laid out.
const LATE: usize = 3;
const UNLIKE: usize = 4;
/// The pages could not be asked without waiting; a heap was refused; a
/// placement was refused (the caller then makes the copy on its own).
const BUSY: usize = 5;
const NO_HEAP: usize = 6;
const REFUSED: usize = 7;
const COUNTS: usize = 8;
static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];
/// Of the layout made last: members, the bytes of a host copy each, the
/// heaps' bytes.
static LAST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// The title made `object`, of host description `desc`, at `[address,
/// end)` (a buffer's: its bytes on 64 KiB): a member, if the address is in
/// the pool.
/// `casts`: the formats a texture's host copy is made castable to.
pub(crate) fn member(object: usize, address: usize, end: usize, desc: D3D12_RESOURCE_DESC, casts: Box<[u32]>) {
    if crate::regions::pool_range_of(address).is_none() {
        return;
    }
    state().get_or_insert_with(State::default).members.insert(address, Member { object, end, desc, casts });
}

/// `object` at `address` ended.
pub(crate) fn gone(object: usize, address: usize) {
    let mut g = state();
    let Some(s) = g.as_mut() else { return };
    if s.members.get(&address).is_some_and(|m| m.object == object) {
        s.members.remove(&address);
    }
}

/// Where the host copy of the texture at `address`, of host description
/// `desc`, is placed: the heap and the offset. `None`: it is made with
/// memory of its own.
pub(crate) fn texture(address: usize, desc: &D3D12_RESOURCE_DESC) -> Option<(ID3D12Heap, u64)> {
    let found = place(address, desc);
    if found.is_some() {
        COUNT[PLACED_TEXTURES].fetch_add(1, Relaxed);
    }
    found
}

/// As [`texture`], for the host copy of the buffer at `address` of `size`
/// bytes (on 64 KiB).
pub(crate) fn buffer(address: usize, size: u64) -> Option<(ID3D12Heap, u64)> {
    let found = place(address, &buffer_desc(size));
    if found.is_some() {
        COUNT[PLACED_BUFFERS].fetch_add(1, Relaxed);
    }
    found
}

/// A placement the host refused: the caller made the copy on its own.
pub(crate) fn refused() {
    COUNT[REFUSED].fetch_add(1, Relaxed);
}

/// `resource`, placed in `heap`, holds it until the host destroys it.
/// `false` where it cannot be made to (said once): the caller lets the
/// resource go and makes the copy on its own.
pub(crate) fn hold(resource: &ID3D12Resource, heap: &ID3D12Heap) -> bool {
    // {8E0B2F64-6C1D-4E57-9A33-51D0C7A4E2B9}
    const KEY: windows::core::GUID = windows::core::GUID::from_u128(0x8e0b2f64_6c1d_4e57_9a33_51d0c7a4e2b9);
    // SAFETY: a plain call on a live object; the host takes a reference of
    // its own to the heap and releases it when it destroys the resource.
    match unsafe { resource.SetPrivateDataInterface(&KEY, heap) } {
        Ok(()) => true,
        Err(e) => {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| tracing::warn!(error = %e, "alias pool: a resource placed in its heap could not be made to hold the heap: made on its own (said once)"));
            false
        }
    }
}

/// The description of a host buffer of `size` bytes, as
/// `Host::uav_buffer_from` makes it.
pub(crate) fn buffer_desc(size: u64) -> D3D12_RESOURCE_DESC {
    use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_TEXTURE_LAYOUT_ROW_MAJOR};
    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size.max(1),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    }
}

fn same(a: &D3D12_RESOURCE_DESC, b: &D3D12_RESOURCE_DESC) -> bool {
    (a.Dimension, a.Width, a.Height, a.DepthOrArraySize, a.MipLevels, a.Format, a.SampleDesc.Count, a.SampleDesc.Quality, a.Flags)
        == (b.Dimension, b.Width, b.Height, b.DepthOrArraySize, b.MipLevels, b.Format, b.SampleDesc.Count, b.SampleDesc.Quality, b.Flags)
}

fn high_residency_requested(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| value == "1")
}

fn supports_high_residency(native_windows: bool, discrete_nvidia: bool, budget: Option<u64>) -> bool {
    native_windows && discrete_nvidia
        && budget.is_some_and(|budget| (1..crate::cardmem::SHARE_UNDER).contains(&budget))
}

/// Decide once, outside the pool lock, using the effective DXGI budget.
/// An explicit alias sharing override alone cannot enable high priority.
fn high_residency_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        if !high_residency_requested(std::env::var_os("LARP_RESIDENCY_ALIAS_POOL").as_deref()) {
            tracing::info!("alias pool: high residency priority off (LARP_RESIDENCY_ALIAS_POOL)");
            return false;
        }
        let native_windows = cfg!(windows) && !crate::host::on_wine();
        let discrete_nvidia = native_windows && crate::host::host().is_some_and(crate::host::Host::is_discrete_nvidia);
        let budget = if discrete_nvidia { crate::cardmem::figures().map(|figures| figures.budget) } else { None };
        let enabled = supports_high_residency(native_windows, discrete_nvidia, budget);
        tracing::info!(enabled, native_windows, discrete_nvidia, budget_mib = ?budget.map(|bytes| bytes >> 20),
            "alias pool: high residency priority requested (LARP_RESIDENCY_ALIAS_POOL)");
        enabled
    })
}

fn set_high_residency(device: &ID3D12Device, heap: &ID3D12Heap) -> windows::core::Result<()> {
    let device: ID3D12Device1 = device.cast()?;
    let heap: ID3D12Pageable = heap.cast()?;
    let objects = [Some(heap)];
    let priorities = [D3D12_RESIDENCY_PRIORITY_HIGH];
    // SAFETY: the arrays contain one live owning heap and its priority.
    unsafe { device.SetResidencyPriority(1, objects.as_ptr(), priorities.as_ptr()) }
}

fn place(address: usize, desc: &D3D12_RESOURCE_DESC) -> Option<(ID3D12Heap, u64)> {
    let range = crate::regions::pool_range_of(address)?;
    if !crate::cardmem::share_pool() {
        return None;
    }
    let high_residency = high_residency_enabled();
    let placement = crate::regions::pool_placements();
    let mut g = state();
    let s = g.as_mut()?;
    if !s.layouts.iter().any(|l| l.range == range && l.placement == placement) {
        // The layouts of placements before this one go, and of reservations
        // the title freed: their heaps stay with what is still placed in
        // them.
        let live = crate::regions::pool_ranges();
        s.layouts.retain(|l| l.placement == placement && live.contains(&l.range));
        s.refused.retain(|r| r.2 == placement && live.contains(&(r.0, r.1)));
        if s.refused.contains(&(range.0, range.1, placement)) {
            return None;
        }
        match lay_out(&s.members, range, placement, high_residency) {
            Ok(layout) => s.layouts.push(layout),
            Err(Why::Busy) => {
                COUNT[BUSY].fetch_add(1, Relaxed);
                return None;
            }
            Err(Why::NoHeap) => {
                COUNT[NO_HEAP].fetch_add(1, Relaxed);
                s.refused.push((range.0, range.1, placement));
                return None;
            }
        }
    }
    let layout = s.layouts.iter().find(|l| l.range == range && l.placement == placement)?;
    let Some(place) = layout.places.get(&address) else {
        COUNT[LATE].fetch_add(1, Relaxed);
        return None;
    };
    if !same(&place.desc, desc) {
        COUNT[UNLIKE].fetch_add(1, Relaxed);
        return None;
    }
    Some((layout.heaps[place.heap].clone(), place.offset))
}

enum Why {
    Busy,
    NoHeap,
}

/// Which heap a resource of `desc` goes in on a host whose heaps hold one
/// kind: targets, other textures, buffers.
fn kind(desc: &D3D12_RESOURCE_DESC) -> usize {
    if desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
        2
    } else if (desc.Flags & (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL)).0 != 0 {
        0
    } else {
        1
    }
}

struct LayoutMember {
    address: usize,
    end: usize,
    desc: D3D12_RESOURCE_DESC,
    size: u64,
    alignment: u64,
    heap: usize,
}

fn member_pages(pages: &[(usize, [usize; 2])], start: usize, end: usize) -> &[(usize, [usize; 2])] {
    if start >= end {
        return &[];
    }
    let first = pages.partition_point(|p| p.0 < (start & !(PAGE - 1)));
    let past = pages[first..].partition_point(|p| p.0 < end);
    &pages[first..first + past]
}

/// How many bytes of one host allocation may lie over another. The host
/// can pad or expand each resource differently, so both fractions must fit.
fn overlap_limits(ones: &[LayoutMember], pages: &[(usize, [usize; 2])], limit_bytes: bool) -> Vec<Vec<u64>> {
    let mut by_page: HashMap<[usize; 2], Vec<(usize, usize, usize)>> = HashMap::new();
    for (i, one) in ones.iter().enumerate() {
        for &(base, physical) in member_pages(pages, one.address, one.end) {
            by_page.entry(physical).or_default().push((i, one.address.saturating_sub(base), (one.end - base).min(PAGE)));
        }
    }
    let mut limits = vec![vec![0u64; ones.len()]; ones.len()];
    for spans in by_page.values_mut() {
        // A physical page can be mapped at several virtual addresses in
        // the same member. Count each physical byte only once per member.
        spans.sort_unstable();
        spans.dedup_by(|next, prev| {
            if next.0 == prev.0 && next.1 <= prev.2 {
                prev.2 = prev.2.max(next.2);
                true
            } else {
                false
            }
        });
        for (index, &(i, start, end)) in spans.iter().enumerate() {
            for &(j, other_start, other_end) in &spans[index + 1..] {
                if i != j {
                    if limit_bytes {
                        limits[i][j] += end.min(other_end).saturating_sub(start.max(other_start)) as u64;
                    } else {
                        limits[i][j] = u64::MAX;
                    }
                }
            }
        }
    }
    let scaled = |count: u64, m: &LayoutMember| (u128::from(count) * u128::from(m.size) / (m.end - m.address) as u128) as u64;
    for i in 0..ones.len() {
        for j in i + 1..ones.len() {
            let bytes = limits[i][j];
            if limit_bytes && bytes > 0 {
                limits[i][j] = scaled(bytes, &ones[i]).min(scaled(bytes, &ones[j]));
            }
            limits[j][i] = limits[i][j];
        }
    }
    limits
}

fn first_fit(ends: &[u64], alignment: u64, size: u64, placed: &[(u64, u64, usize)], limits: &[u64]) -> Option<u64> {
    ends.iter().filter_map(|end| end.checked_next_multiple_of(alignment)).find(|&offset| {
        offset.checked_add(size).is_some_and(|end| {
            placed.iter().all(|&(from, to, j)| end.min(to).saturating_sub(offset.max(from)) <= limits[j])
        })
    })
}

/// The layout of reservation `range`, the pool's `placement`th, for
/// `members` (module comment).
fn lay_out(members: &BTreeMap<usize, Member>, range: (usize, usize), placement: u64, high_residency: bool) -> Result<Layout, Why> {
    let host = crate::host::host().ok_or(Why::NoHeap)?;
    let pages = crate::regions::pool_pages(range.0, range.1).ok_or(Why::Busy)?;
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS::default();
    // SAFETY: a plain query into a structure of the size given.
    let one_heap = unsafe {
        host.device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS,
            (&raw mut options).cast(),
            size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS>() as u32,
        )
    }
    .is_ok()
        && options.ResourceHeapTier.0 >= D3D12_RESOURCE_HEAP_TIER_2.0;
    let mut ones = Vec::new();
    for (&address, m) in members.range(range.0..range.1) {
        // One the title gave no pages has no memory of the pool's.
        if member_pages(&pages, address, m.end).is_empty() {
            continue;
        }
        let (size, alignment) = if m.desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
            (m.desc.Width.next_multiple_of(PAGE as u64), PAGE as u64)
        } else {
            // SAFETY: a plain query on a live device.
            let info = unsafe { host.device.GetResourceAllocationInfo(0, &[m.desc]) };
            if info.SizeInBytes == u64::MAX || info.Alignment == 0 {
                continue;
            }
            // What it takes made castable, where the host says: no less
            // than that.
            let castable = castable_info(host, &m.desc, &m.casts);
            (
                info.SizeInBytes.max(castable.map_or(0, |c| c.0)),
                info.Alignment.max(castable.map_or(0, |c| c.1)).max(PAGE as u64),
            )
        };
        ones.push(LayoutMember { address, end: m.end, desc: m.desc, size, alignment, heap: if one_heap { 0 } else { kind(&m.desc) } });
    }
    let limit_bytes = cfg!(windows) && !crate::host::on_wine() && host.is_discrete_nvidia();
    let limits = overlap_limits(&ones, &pages, limit_bytes);
    // Largest first, each at the lowest offset (0, or the end of one
    // placed) where everything placed that it would overlap shares a page
    // with it.
    let mut order: Vec<usize> = (0..ones.len()).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(ones[i].size), ones[i].address));
    let heaps_n = if one_heap { 1 } else { 3 };
    let mut placed: Vec<Vec<(u64, u64, usize)>> = vec![Vec::new(); heaps_n];
    let mut ends: Vec<Vec<u64>> = vec![vec![0]; heaps_n];
    let mut offsets = vec![0u64; ones.len()];
    for &i in &order {
        let one = &ones[i];
        let there = &mut placed[one.heap];
        let at = first_fit(&ends[one.heap], one.alignment, one.size, there, &limits[i]).ok_or(Why::NoHeap)?;
        offsets[i] = at;
        there.push((at, at + one.size, i));
        let end = at + one.size;
        let ends = &mut ends[one.heap];
        if let Err(spot) = ends.binary_search(&end) {
            ends.insert(spot, end);
        }
    }
    let flags: [D3D12_HEAP_FLAGS; 3] = if one_heap {
        [D3D12_HEAP_FLAG_NONE; 3]
    } else {
        [D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES, D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS]
    };
    let mut heaps: Vec<ID3D12Heap> = Vec::new();
    let mut held = 0u64;
    for (n, there) in placed.iter().enumerate() {
        let top = there.iter().map(|p| p.1).max().unwrap_or(0).max(PAGE as u64).next_multiple_of(PAGE as u64);
        let alignment = there.iter().map(|p| ones[p.2].alignment).max().unwrap_or(PAGE as u64);
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: top.next_multiple_of(alignment),
            Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Alignment: alignment,
            Flags: flags[n],
        };
        let mut heap: Option<ID3D12Heap> = None;
        // SAFETY: plain creation.
        let made = unsafe { host.device.CreateHeap(&desc, &mut heap) };
        let Some(heap) = made.as_ref().ok().and(heap) else {
            tracing::warn!(
                error = ?made.err(),
                bytes = desc.SizeInBytes,
                "alias pool: no heap for its host copies: each gets memory of its own"
            );
            return Err(Why::NoHeap);
        };
        if high_residency {
            match set_high_residency(&host.device, &heap) {
                Ok(()) => tracing::info!(heap = n, bytes = desc.SizeInBytes, "alias pool: high residency priority applied"),
                Err(error) => tracing::warn!(heap = n, error = %error, "alias pool: high residency priority unavailable, using the default"),
            }
        }
        crate::hostmem::heap(crate::hostmem::Pool::AliasPool, &heap);
        crate::host::name(&heap, || format!("the alias pool {:#x}+{:#x}, heap {n}", range.0, range.1 - range.0));
        held += desc.SizeInBytes;
        heaps.push(heap);
    }
    let own: u64 = ones.iter().map(|o| o.size).sum();
    COUNT[LAID_OUT].fetch_add(1, Relaxed);
    LAST[0].store(ones.len() as u64, Relaxed);
    LAST[1].store(own, Relaxed);
    LAST[2].store(held, Relaxed);
    tracing::info!(
        shared_byte_limit = limit_bytes,
        "alias pool: {:#x}+{:#x} laid out on the host: {} members of {} with pages under them, {} MB with memory of its \
         own each, {} MB in {} heap(s), members overlapping only where the title has them share a page",
        range.0,
        range.1 - range.0,
        ones.len(),
        members.range(range.0..range.1).count(),
        own >> 20,
        held >> 20,
        heaps.len(),
    );
    let places = ones
        .iter()
        .enumerate()
        .map(|(i, o)| (o.address, Place { heap: o.heap, offset: offsets[i], desc: o.desc }))
        .collect();
    Ok(Layout { range, placement, heaps, places })
}

/// The size and alignment of a texture of `desc` made castable to `casts`,
/// where there are any and the host has the call that says.
fn castable_info(host: &crate::host::Host, desc: &D3D12_RESOURCE_DESC, casts: &[u32]) -> Option<(u64, u64)> {
    use windows::Win32::Graphics::Direct3D12::{D3D12_MIP_REGION, D3D12_RESOURCE_DESC1, ID3D12Device12};
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
    if casts.is_empty() {
        return None;
    }
    let device: ID3D12Device12 = host.device.cast().ok()?;
    let desc1 = D3D12_RESOURCE_DESC1 {
        Dimension: desc.Dimension,
        Alignment: desc.Alignment,
        Width: desc.Width,
        Height: desc.Height,
        DepthOrArraySize: desc.DepthOrArraySize,
        MipLevels: desc.MipLevels,
        Format: desc.Format,
        SampleDesc: desc.SampleDesc,
        Layout: desc.Layout,
        Flags: desc.Flags,
        SamplerFeedbackMipRegion: D3D12_MIP_REGION::default(),
    };
    let formats: Vec<DXGI_FORMAT> = casts.iter().map(|&f| DXGI_FORMAT(f as i32)).collect();
    let (count, list) = (formats.len() as u32, formats.as_ptr());
    // SAFETY: one description, its one list of `count` formats.
    let info = unsafe { device.GetResourceAllocationInfo3(0, 1, &desc1, Some(&count), Some(&list), None) };
    (info.SizeInBytes != u64::MAX && info.Alignment != 0).then_some((info.SizeInBytes, info.Alignment))
}

/// The diagnostics report's line.
#[cfg(feature = "diagnostics")]
pub(crate) fn report() {
    let c: [u64; COUNTS] = std::array::from_fn(|i| COUNT[i].load(Relaxed));
    let members = state().as_ref().map_or(0, |s| s.members.len());
    tracing::debug!(
        "memory of the alias pool, shared on the host (on: {}): {members} title objects in it now; layouts made {}, the last \
         of {} members, {} MB with memory of its own each, {} MB in its heaps; host copies placed in a heap since the start: \
         {} textures, {} buffers; made with memory of their own: {} not in the layout (made after it), {} of another \
         description than laid out, {} whose placement the host refused (each expected 0); layouts put off because the \
         pages' table was busy {}, heaps refused {}",
        u8::from(crate::cardmem::share_pool()),
        c[LAID_OUT],
        LAST[0].load(Relaxed),
        LAST[1].load(Relaxed) >> 20,
        LAST[2].load(Relaxed) >> 20,
        c[PLACED_TEXTURES],
        c[PLACED_BUFFERS],
        c[LATE],
        c[UNLIKE],
        c[REFUSED],
        c[BUSY],
        c[NO_HEAP],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn footprint(address: usize, end: usize, host_pages: u64) -> LayoutMember {
        LayoutMember { address, end, desc: Default::default(), size: host_pages * PAGE as u64, alignment: PAGE as u64, heap: 0 }
    }

    #[test]
    fn partly_shared_pages_bound_placement_in_both_host_footprints() {
        let p = PAGE as u64;
        let pages = [(0, [1, 7]), (PAGE, [1, 7]), (2 * PAGE, [1, 7]), (3 * PAGE, [2, 7])];
        let ones = [
            footprint(PAGE / 4, 3 * PAGE / 4, 4),
            footprint(PAGE + 3 * PAGE / 4, 2 * PAGE, 1),
            footprint(2 * PAGE + PAGE / 2, 3 * PAGE, 2),
            footprint(3 * PAGE, 4 * PAGE, 4),
        ];
        let limits = overlap_limits(&ones, &pages, true);
        assert_eq!(limits[0], [0, 0, p, 0]);
        assert_eq!(limits[2][0], p);
        let placed = [(0, 4 * p, 0)];
        let ends = [0, 2 * p, 3 * p, 4 * p];
        assert_eq!(first_fit(&ends, p, 2 * p, &placed, &limits[2]), Some(3 * p));
        assert_eq!(first_fit(&ends, p, p, &placed, &limits[1]), Some(4 * p));

        let page_only = overlap_limits(&ones, &pages, false);
        assert_eq!(first_fit(&ends, p, p, &placed, &page_only[1]), Some(0));
        assert_eq!(page_only[0][3], 0);
    }

    #[test]
    fn repeated_mappings_count_each_shared_byte_once_and_fully_shared_members_can_still_alias() {
        let p = PAGE as u64;
        let pages = [(0, [0, 9]), (PAGE, [0, 9]), (2 * PAGE, [0, 9]), (4 * PAGE, [0, 9])];
        let ones = [footprint(0, 2 * PAGE, 2), footprint(2 * PAGE, 3 * PAGE, 4), footprint(4 * PAGE, 5 * PAGE, 1)];
        let limits = overlap_limits(&ones, &pages, true);
        assert_eq!(limits[0][1], p);
        assert_eq!(first_fit(&[0, 2 * p], p, 4 * p, &[(0, 2 * p, 0)], &limits[1]), Some(2 * p));
        assert_eq!(first_fit(&[0, 4 * p], p, p, &[(0, 4 * p, 1)], &limits[2]), Some(0));
        assert!(member_pages(&pages, 3 * PAGE, 4 * PAGE).is_empty());
        assert!(member_pages(&pages, 1, 1).is_empty());
    }

    #[test]
    fn alias_pool_residency_requires_explicit_opt_in() {
        assert!(high_residency_requested(Some(OsStr::new("1"))));
        assert!(!high_residency_requested(None));
        for value in ["", "0", "2", "on", "invalid"] {
            assert!(!high_residency_requested(Some(OsStr::new(value))));
        }
    }

    #[test]
    fn alias_pool_residency_requires_native_nvidia_and_a_known_low_budget() {
        let cap = crate::cardmem::SHARE_UNDER;
        assert!(supports_high_residency(true, true, Some(cap - 1)));
        assert!(!supports_high_residency(false, true, Some(cap - 1)));
        assert!(!supports_high_residency(true, false, Some(cap - 1)));
        for budget in [None, Some(0), Some(cap), Some(cap + 1)] {
            assert!(!supports_high_residency(true, true, budget));
        }
    }

    #[test]
    #[ignore = "requires a native Windows NVIDIA device and the D3D12 Debug Layer"]
    fn alias_pool_heap_accepts_high_residency_with_debug_layer() {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        use windows::Win32::Graphics::Direct3D12::{D3D12CreateDevice, D3D12GetDebugInterface, ID3D12Debug, ID3D12InfoQueue};
        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIFactory4};

        assert!(!crate::host::on_wine(), "native Windows required");
        // SAFETY: all D3D12 handles and input buffers are created here and remain live for each call.
        unsafe {
            let mut debug: Option<ID3D12Debug> = None;
            D3D12GetDebugInterface(&mut debug).expect("D3D12 Debug Layer from Graphics Tools");
            debug.expect("D3D12 Debug Layer").EnableDebugLayer();

            let factory = CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI factory");
            let adapter = (0..)
                .map_while(|index| factory.EnumAdapters1(index).ok())
                .find(|adapter| adapter.GetDesc1().is_ok_and(|desc| desc.VendorId == 0x10de && desc.DedicatedVideoMemory > 0))
                .expect("a discrete NVIDIA adapter");
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("D3D12 device creation");
            let device = device.expect("D3D12 device");
            let info: ID3D12InfoQueue = device.cast().expect("D3D12 Debug Layer message queue");
            info.ClearStoredMessages();

            let desc = D3D12_HEAP_DESC {
                SizeInBytes: PAGE as u64,
                Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                Alignment: PAGE as u64,
                Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES,
            };
            let mut heap: Option<ID3D12Heap> = None;
            device.CreateHeap(&desc, &mut heap).expect("render target heap");
            set_high_residency(&device, heap.as_ref().expect("render target heap")).expect("high residency priority");
            assert_eq!(info.GetNumStoredMessages(), 0, "D3D12 Debug Layer messages");
            device.GetDeviceRemovedReason().expect("device remains available");
        }
    }
}
