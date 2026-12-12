//! The performance panel, in the output's top left corner
//! ([`super::show_in_corner`]): the title's frame rate and frame time over
//! the last second (with the rate frame generation presents at, while it
//! runs, in brackets after the title's), the last XeFG SDK present count
//! when XeFG is selected, and a graph of the last frames'
//! times, the same pair
//! for the slowest hundredth and thousandth of the last minute's frames and
//! for its longest frame, how busy the card is and what a frame copies, the
//! process's and the card's memory (VRAM use, streaming target and DXGI
//! budget), what of the card's memory each of the layer's
//! pools holds (`crate::hostmem`), and the host pipelines made and being
//! made. F9 cycles hidden, a single-line miniature and the detailed panel.
//! At startup `LARP_PERF_OVERLAY=1` shows the detailed panel and
//! `LARP_PERF_OVERLAY=mini` shows the miniature. The
//! settings menu, in the middle, shows beside it.
//!
//! Hidden, a present reads one atomic here. Shown, each of the title's
//! frames at the host's present notes its time ([`frame`]), and four times a
//! second a worker makes and draws the panel from the recorded times, the
//! frame line's figures ([`second`]), and the system's memory queries.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// The panel's size: off, a single-line miniature, or the detailed panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    Off = 0,
    Simple = 1,
    Full = 2,
}

impl Size {
    pub fn of(n: u32) -> Size {
        match n % 3 {
            1 => Size::Simple,
            2 => Size::Full,
            _ => Size::Off,
        }
    }
}

/// Presses of F9 so far (`Size::of(TOGGLES)` cycles Off -> Simple -> Full -> Off);
/// [`UNREAD`] until the environment was read.
static TOGGLES: AtomicU32 = AtomicU32::new(UNREAD);
const UNREAD: u32 = u32::MAX;

/// [`TOGGLES`], read from the environment the first time.
fn toggles() -> u32 {
    let t = TOGGLES.load(Ordering::Acquire);
    if t != UNREAD {
        return t;
    }
    let start = match std::env::var("LARP_PERF_OVERLAY").unwrap_or_default().trim().to_ascii_lowercase().as_str() {
        "" | "0" | "off" => Size::Off,
        "mini" | "small" | "simple" => Size::Simple,
        _ => Size::Full,
    };
    let _ = TOGGLES.compare_exchange(UNREAD, start as u32, Ordering::AcqRel, Ordering::Acquire);
    TOGGLES.load(Ordering::Acquire)
}

/// Cycles the performance overlay: Off -> Simple -> Full -> Off.
pub fn toggle() {
    toggles();
    // Under the sampler's lock, so that a panel being made as it is hidden
    // is not shown after.
    let mut held = sampler::lock();
    let next = TOGGLES.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    match Size::of(next) {
        Size::Off => {
            *held = None;
            sampler::clear();
            super::hide_corner();
        }
        Size::Simple | Size::Full => {
            // Preserve collected frame history when switching Simple -> Full
            // and force an immediate redraw on the next frame.
            if let Some(s) = held.as_mut() {
                s.switch_session(next);
            }
        }
    }
}

/// Swap chain presents so far, on either path (the title's frames, and
/// frame generation's own with them).
static PRESENTS: AtomicU64 = AtomicU64::new(0);

/// A swap chain present was made.
pub(crate) fn presented() {
    PRESENTS.fetch_add(1, Ordering::Relaxed);
}

/// Frames shown by a present beyond the one it was given: those Streamline's
/// frame generation adds to it.
pub(crate) fn presented_more(n: u64) {
    PRESENTS.fetch_add(n, Ordering::Relaxed);
}

/// The count reported for one completed present through Intel's swap chain.
/// An unavailable SDK count breaks the output-rate sample window.
pub(crate) fn xefg_presented(shown: Option<u32>) {
    sampler::record_xefg(shown);
}

/// The frame line's figures of its last second, as f32 bits (NaN before
/// the first): the card's busy share in percent, and the megabytes of title
/// memory a frame copied.
static BUSY: AtomicU32 = AtomicU32::new(u32::MAX);
static COPIED: AtomicU32 = AtomicU32::new(u32::MAX);

/// The frame line's figures of the second just counted (`host`'s meter).
pub(crate) fn second(busy_percent: f64, copied_mb: f64) {
    BUSY.store((busy_percent as f32).to_bits(), Ordering::Relaxed);
    COPIED.store((copied_mb as f32).to_bits(), Ordering::Relaxed);
}

/// Thread IDs and kernel + user times from a Windows x64 SystemProcessInformation snapshot.
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
fn process_threads(mut buf: &[u8], me: u32) -> Vec<(u32, u64)> {
    const HEADER: usize = 0x100;
    const THREAD: usize = 0x50;
    while buf.len() >= HEADER {
        let next = u32::from_le_bytes(buf[..4].try_into().unwrap()) as usize;
        let end = if next == 0 { buf.len() } else { next };
        if !(HEADER..=buf.len()).contains(&end) {
            break;
        }
        // UniqueProcessId is at +0x50. +0x68 is the process key (#315).
        let pid = u64::from_le_bytes(buf[0x50..0x58].try_into().unwrap());
        if pid == u64::from(me) {
            let count = u32::from_le_bytes(buf[4..8].try_into().unwrap()) as usize;
            let mut out = Vec::with_capacity(count.min((end - HEADER) / THREAD));
            for thread in buf[HEADER..end].chunks_exact(THREAD).take(count) {
                let tid = u64::from_le_bytes(thread[0x30..0x38].try_into().unwrap()) as u32;
                if tid != 0 {
                    let kernel = i64::from_le_bytes(thread[..8].try_into().unwrap()).max(0) as u64;
                    let user = i64::from_le_bytes(thread[8..16].try_into().unwrap()).max(0) as u64;
                    out.push((tid, kernel + user));
                }
            }
            return out;
        }
        buf = &buf[end..];
    }
    Vec::new()
}

#[cfg(test)]
#[test]
fn thread_sample_matches_the_process_id_and_stays_within_its_record() {
    let mut buf = [0u8; 0x350];
    buf[..4].copy_from_slice(&0x100u32.to_le_bytes());
    buf[0x68..0x70].copy_from_slice(&42u64.to_le_bytes()); // Decoy process key.
    let process = &mut buf[0x100..];
    process[..4].copy_from_slice(&0x150u32.to_le_bytes());
    process[4..8].copy_from_slice(&2u32.to_le_bytes()); // Only one complete thread fits.
    process[0x50..0x58].copy_from_slice(&42u64.to_le_bytes());
    process[0x100..0x108].copy_from_slice(&7i64.to_le_bytes());
    process[0x108..0x110].copy_from_slice(&11i64.to_le_bytes());
    process[0x130..0x138].copy_from_slice(&17u64.to_le_bytes());
    process[0x180..0x188].copy_from_slice(&99u64.to_le_bytes()); // In the next process.
    assert_eq!(process_threads(&buf, 42), [(17, 18)]);
    assert!(process_threads(&buf, 43).is_empty());
}

type CpuPercentages = (f32, f32, Option<f32>);

/// CPU use over the last second or more: this process's and the whole PC's,
/// in percent of all the PC's logical processors, and the busiest thread of
/// this process, in percent of one processor (near 100% that thread is what
/// holds the frame rate back). `None` until two readings a second apart.
/// The thread percentage needs at least one thread common to both readings.
fn cpu_percent() -> Option<CpuPercentages> {
    use std::sync::Mutex;
    use std::time::Instant;

    /// One reading: when, this process's kernel + user time, and the PC's
    /// idle and kernel + user time (all in 100 ns units).
    #[derive(Clone, Copy)]
    struct Reading {
        at: Instant,
        process: u64,
        idle: u64,
        total: u64,
    }
    /// The last reading, the figures of the last full second, and each
    /// thread's kernel + user time at the last reading.
    static LAST: Mutex<(Option<Reading>, Option<CpuPercentages>, Vec<(u32, u64)>)> = Mutex::new((None, None, Vec::new()));

    /// Each thread of this process: its id and kernel + user time (100 ns units).
    /// Uses `NtQuerySystemInformation(SystemProcessInformation)` directly instead
    /// of `CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD)` so it avoids mapping and
    /// unmapping a kernel section (`ZwUnmapViewOfSection`) and ~100 OpenThread
    /// syscalls every second while the F9 overlay is open.
    #[cfg(all(windows, target_arch = "x86_64"))]
    fn threads() -> Vec<(u32, u64)> {
        use std::ffi::c_void;
        use windows_sys::Win32::System::Threading::GetCurrentProcessId;

        #[link(name = "ntdll", kind = "raw-dylib")]
        unsafe extern "system" {
            fn NtQuerySystemInformation(
                class: u32,
                info: *mut c_void,
                len: u32,
                ret_len: *mut u32,
            ) -> i32;
        }

        const SYSTEM_PROCESS_INFORMATION: u32 = 5;
        const STATUS_INFO_LENGTH_MISMATCH: i32 = -1073741820; // 0xC0000004
        static BUF: Mutex<Vec<u8>> = Mutex::new(Vec::new());
        let mut buf = BUF.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if buf.len() < 256 * 1024 {
            buf.resize(256 * 1024, 0);
        }
        let mut ret_len = 0u32;
        for _ in 0..4 {
            // SAFETY: querying SystemProcessInformation into a reusable buffer.
            let st = unsafe {
                NtQuerySystemInformation(
                    SYSTEM_PROCESS_INFORMATION,
                    buf.as_mut_ptr().cast(),
                    buf.len() as u32,
                    &mut ret_len,
                )
            };
            if st >= 0 {
                // SAFETY: plain process ID query.
                let me = unsafe { GetCurrentProcessId() };
                return process_threads(&buf[..ret_len as usize], me);
            }
            if st == STATUS_INFO_LENGTH_MISMATCH {
                let next_len = (ret_len as usize).max(buf.len() * 2).min(32 * 1024 * 1024);
                buf.resize(next_len, 0);
            } else {
                break;
            }
        }
        Vec::new()
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    fn threads() -> Vec<(u32, u64)> {
        Vec::new()
    }

    #[cfg(windows)]
    fn read() -> Option<Reading> {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes};
        let ticks = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
        let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        let (mut idle, mut sys_kernel, mut sys_user) = (zero, zero, zero);
        // SAFETY: plain queries filling the FILETIMEs given.
        let ok = unsafe {
            GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) != 0
                && GetSystemTimes(&mut idle, &mut sys_kernel, &mut sys_user) != 0
        };
        // The PC's kernel time includes its idle time.
        ok.then(|| Reading {
            at: Instant::now(),
            process: ticks(kernel) + ticks(user),
            idle: ticks(idle),
            total: ticks(sys_kernel) + ticks(sys_user),
        })
    }
    #[cfg(not(windows))]
    fn read() -> Option<Reading> {
        None
    }

    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = read()?;
    match last.0 {
        Some(before) if now.at.duration_since(before.at).as_secs_f32() >= 1.0 => {
            let total = now.total.saturating_sub(before.total);
            let wall = now.at.duration_since(before.at).as_secs_f64() * 1e7;
            let threads = threads();
            if total > 0 {
                let busy = total.saturating_sub(now.idle.saturating_sub(before.idle));
                let process = now.process.saturating_sub(before.process);
                let pct = |part: u64| (part as f64 * 100.0 / total as f64).clamp(0.0, 100.0) as f32;
                let busiest = threads
                    .iter()
                    .filter_map(|&(id, t)| last.2.iter().find(|p| p.0 == id).map(|p| t.saturating_sub(p.1)))
                    .max();
                let one_core = busiest.map(|t| (t as f64 * 100.0 / wall).clamp(0.0, 100.0) as f32);
                last.1 = Some((pct(process), pct(busy), one_core));
            }
            last.0 = Some(now);
            last.2 = threads;
        }
        Some(_) => {}
        None => {
            last.0 = Some(now);
            last.2 = threads();
        }
    }
    last.1
}

pub(crate) use sampler::frame;
pub(super) use sampler::{drawn, off_present};

/// Frame times (ms) for the 1% low, 0.1% low, and longest frame. Uses
/// `select_nth_unstable_by` for the mean duration of the slowest fraction.
pub(super) fn frame_lows(times: impl ExactSizeIterator<Item = f32>) -> Option<[f32; 3]> {
    let count = times.len();
    if count < 100 {
        return None;
    }
    let mut samples: Vec<_> = times.collect();
    let one = count.div_ceil(100);
    let tenth = count.div_ceil(1000);
    let descending = |a: &f32, b: &f32| b.total_cmp(a);
    samples.select_nth_unstable_by(one - 1, descending);
    let tail = &mut samples[..one];
    tail.sort_unstable_by(descending);
    Some([
        tail.iter().sum::<f32>() / one as f32,
        tail[..tenth].iter().sum::<f32>() / tenth as f32,
        tail[0],
    ])
}

#[cfg(test)]
#[test]
fn frame_lows_match_the_sorted_tail_across_cutoffs_and_ties() {
    for n in [0usize, 99, 100, 101, 200, 999, 1000, 1001, 3600] {
        let mut times: Vec<_> = (0..n).map(|i| (i * 37 % 53 + 5) as f32).collect();
        let got = frame_lows(times.iter().copied());
        if n < 100 {
            assert_eq!(got, None);
            continue;
        }
        times.sort_by(|a, b| b.total_cmp(a));
        let mean = |k: usize| times[..k].iter().sum::<f32>() / k as f32;
        assert_eq!(got, Some([mean(n.div_ceil(100)), mean(n.div_ceil(1000)), times[0]]));
    }
}

mod sampler {
    use std::collections::VecDeque;
    use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
    use std::time::{Duration, Instant};

    use super::super::{Band, CornerOutput, Panel, Place as OverlayPlace, Prepared, Row, Span, Tone, mark_shown, prepare_corner};
    use crate::hostmem::{Place, Pool};
    use super::{BUSY, COPIED, Ordering, PRESENTS, Size, TOGGLES, frame_lows, toggles};

    /// The panel's width in characters. The graph has a bar for each three
    /// pixels of it before scaling ([`GRAPH`] frames).
    const COLUMNS: u16 = 30;
    const GRAPH: usize = COLUMNS as usize * 4;
    /// How often the panel is made anew.
    const REFRESH: Duration = Duration::from_millis(250);
    /// The frames the rate and the time are of: the last second's.
    const RATE_OVER_MS: f32 = 1000.0;
    /// The frames the lows and the longest frame are of: the last minute's.
    const LOWS_OVER_MS: f32 = 60_000.0;
    const MINI_WARMUP_MS: f32 = 100.0;
    /// The samples of the presents' count the presented rate is over (the
    /// last second's, at [`REFRESH`]).
    const PRESENT_SAMPLES: usize = 5;

    /// What the panel is made from, kept while it shows.
    pub(super) struct Sampler {
        /// The [`TOGGLES`] it was started at: shown again, it starts anew.
        toggles: u32,
        last: Instant,
        /// The last frames' times, milliseconds, oldest first.
        times: VecDeque<f32>,
        /// The times of the last [`LOWS_OVER_MS`] of frames, oldest first,
        /// and their sum.
        minute: VecDeque<f32>,
        minute_ms: f32,
        refreshed: Option<Instant>,
        presents: PresentCounts,
    }

    struct Rates {
        fps: f32,
        frame_ms: f32,
        presented_fps: Option<f64>,
    }

    #[derive(Clone, Default)]
    struct PresentCounts {
        samples: VecDeque<(Instant, u64)>,
        xefg: Option<XeFgCounts>,
    }

    #[derive(Clone, Default)]
    struct XeFgCounts {
        last: Option<u32>,
        total: u64,
    }

    impl PresentCounts {
        fn record_xefg(&mut self, shown: Option<u32>) {
            if self.xefg.is_none() || shown.is_none() {
                self.samples.clear();
            }
            let sdk = self.xefg.get_or_insert_with(XeFgCounts::default);
            sdk.last = shown;
            sdk.total += u64::from(shown.unwrap_or(0));
        }

        fn sample(&mut self, now: Instant, application: u64, intel: bool) {
            if !intel && self.xefg.take().is_some() {
                self.samples.clear();
            }
            let count = match &self.xefg {
                Some(sdk) if sdk.last.is_none() => return,
                Some(sdk) => sdk.total,
                None if intel => return,
                None => application,
            };
            self.samples.push_back((now, count));
            if self.samples.len() > PRESENT_SAMPLES {
                self.samples.pop_front();
            }
        }

        fn fps(&self, application_fg: bool) -> Option<f64> {
            if self.xefg.is_none() && !application_fg {
                return None;
            }
            let (t0, c0) = *self.samples.front()?;
            let (t1, c1) = *self.samples.back()?;
            (t1 > t0).then(|| (c1 - c0) as f64 / t1.duration_since(t0).as_secs_f64())
        }
    }

    impl Sampler {
        fn new(toggles: u32, now: Instant) -> Self {
            Self {
                toggles,
                last: now,
                times: VecDeque::with_capacity(GRAPH + 1),
                minute: VecDeque::new(),
                minute_ms: 0.0,
                refreshed: None,
                presents: PresentCounts::default(),
            }
        }

        pub(super) fn switch_session(&mut self, toggles: u32) {
            self.toggles = toggles;
            // Force refresh on the very next present without discarding samples.
            self.refreshed = Some(self.last.checked_sub(REFRESH).unwrap_or(self.last));
        }

        /// Copies into previously used buffers when the worker has returned them.
        fn copy_from(&mut self, from: &Self) {
            self.toggles = from.toggles;
            self.last = from.last;
            self.minute_ms = from.minute_ms;
            self.refreshed = from.refreshed;
            self.times.clone_from(&from.times);
            self.minute.clone_from(&from.minute);
            self.presents.clone_from(&from.presents);
        }
    }

    static SAMPLER: Mutex<Option<Sampler>> = Mutex::new(None);

    pub(super) fn lock() -> MutexGuard<'static, Option<Sampler>> {
        SAMPLER.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn record_xefg(shown: Option<u32>) {
        if let Some(sampler) = lock().as_mut() {
            sampler.presents.record_xefg(shown);
        }
    }

    /// The latest work and last prepared upload for the current show of F9.
    /// Rasterization, memory queries, and D3D12 allocation all run outside
    /// this lock.
    #[derive(Default)]
    struct Work {
        session: u32,
        output: Option<CornerOutput>,
        pending: Option<Sampler>,
        spare: Option<Sampler>,
        drawn: Option<Prepared>,
        changed: bool,
    }

    static WORK: Mutex<Work> = Mutex::new(Work {
        session: 0,
        output: None,
        pending: None,
        spare: None,
        drawn: None,
        changed: false,
    });
    static WAKE: Condvar = Condvar::new();
    static WORKER: OnceLock<bool> = OnceLock::new();

    pub(in crate::overlay) fn off_present() -> bool {
        WORKER.get().copied().unwrap_or(false)
    }

    fn start_worker() -> bool {
        *WORKER.get_or_init(|| {
            match std::thread::Builder::new().name("larp-perf-overlay".into()).spawn(draw_panels) {
                Ok(_) => true,
                Err(error) => {
                    tracing::warn!(%error, "performance overlay: falling back to drawing on present");
                    false
                }
            }
        })
    }

    pub(in crate::overlay) fn drawn(output: CornerOutput) -> Option<Prepared> {
        let mut work = WORK.lock().unwrap_or_else(|e| e.into_inner());
        if Size::of(work.session) == Size::Off {
            return None;
        }
        if work.output == Some(output) {
            return work.drawn.clone();
        }
        work.output = Some(output);
        let previous = work.drawn.take();
        work.changed = true;
        WAKE.notify_one();
        drop(work);
        drop(previous);
        None
    }

    pub(super) fn clear() {
        let previous = {
            let mut work = WORK.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *work)
        };
        drop(previous);
    }

    fn stage(sampler: &Sampler) {
        let mut work = WORK.lock().unwrap_or_else(|e| e.into_inner());
        let new_session = work.session != sampler.toggles;
        work.session = sampler.toggles;
        let mut figures = work.pending.take().or_else(|| work.spare.take())
            .unwrap_or_else(|| Sampler::new(sampler.toggles, sampler.last));
        figures.copy_from(sampler);
        work.pending = Some(figures);
        work.changed = true;
        WAKE.notify_one();
        drop(work);
        if new_session {
            mark_shown(OverlayPlace::Corner);
        }
    }

    fn draw_panels() {
        let mut panel = None;
        loop {
            let (session, output, figures) = {
                let work = WORK.lock().unwrap_or_else(|e| e.into_inner());
                let mut work = WAKE.wait_while(work, |work| !work.changed).unwrap_or_else(|e| e.into_inner());
                work.changed = false;
                (work.session, work.output, work.pending.take())
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if let Some(figures) = &figures {
                    let made = figures.panel();
                    let made = if Size::of(figures.toggles) == Size::Full {
                        let minimum = panel.as_ref().filter(|(shown, _)| *shown == session)
                            .map_or(COLUMNS, |(_, previous): &(u32, Panel)| previous.columns);
                        made.fit(minimum)
                    } else {
                        made
                    };
                    panel = Some((session, made));
                }
                let (made_for, panel) = panel.as_ref()?;
                if *made_for != session {
                    return None;
                }
                prepare_corner(panel, output?)
            }));
            let ready = result.unwrap_or_else(|_| {
                tracing::warn!("performance overlay: drawing panicked");
                None
            });
            let previous = {
                let mut work = WORK.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(figures) = figures
                    && work.spare.is_none()
                {
                    work.spare = Some(figures);
                }
                match ready {
                    Some(ready) if work.session == session && work.output == output => work.drawn.replace(ready),
                    other => other,
                }
            };
            drop(previous);
        }
    }

    /// One of the title's frames reached the host's present (on either
    /// path).
    pub(crate) fn frame() {
        if Size::of(toggles()) == Size::Off {
            return;
        }
        let mut held = lock();
        let t = TOGGLES.load(Ordering::Acquire);
        if Size::of(t) == Size::Off {
            return;
        }
        let now = Instant::now();
        if held.as_ref().is_none_or(|s| s.toggles != t) {
            *held = Some(Sampler::new(t, now));
        }
        let s = held.as_mut().expect("made above");
        if now > s.last {
            let ms = now.duration_since(s.last).as_secs_f32() * 1000.0;
            s.times.push_back(ms);
            if s.times.len() > GRAPH {
                s.times.pop_front();
            }
            s.minute.push_back(ms);
            s.minute_ms += ms;
            while s.minute.len() > 1 && s.minute_ms - s.minute[0] >= LOWS_OVER_MS {
                s.minute_ms -= s.minute.pop_front().unwrap_or(0.0);
            }
        }
        s.last = now;
        if Size::of(s.toggles) == Size::Simple && s.minute_ms < MINI_WARMUP_MS {
            return;
        }
        if s.refreshed.is_some_and(|at| now.duration_since(at) < REFRESH) {
            return;
        }
        s.refreshed = Some(now);
        s.presents.sample(now, PRESENTS.load(Ordering::Relaxed), crate::xefg::presents());
        if start_worker() {
            stage(s);
        } else {
            super::super::show_in_corner(s.panel());
        }
    }

    fn span(column: u16, text: impl Into<String>, tone: Tone) -> Span {
        Span {
            column,
            text: text.into(),
            tone,
        }
    }

    /// A span that ends at the panel's right edge.
    fn right(text: impl Into<String>, tone: Tone) -> Span {
        let text = text.into();
        span(COLUMNS.saturating_sub(larp_core::i18n::display_width(&text) as u16), text, tone)
    }

    /// A row of a label at the left and its value at the right.
    fn line(label: &str, value: impl Into<String>, tone: Tone) -> Row {
        Row {
            band: Band::Plain,
            spans: vec![span(0, label, Tone::Dim), right(value, tone)],
        }
    }

    fn sdk_frames(count: Option<u32>) -> String {
        count.map_or_else(|| "-".to_owned(), |frames| frames.to_string())
    }

    /// A frame time as the rate it makes and itself, in the columns every
    /// such row shares: "<rate> fps  <time> ms", the time with a decimal
    /// under 100 ms.
    fn rate_and_time(ms: f32) -> String {
        let time = if ms < 99.95 { format!("{ms:.1}") } else { format!("{ms:.0}") };
        format!("{:>3.0} fps {time:>6} ms", 1000.0 / ms.max(0.001))
    }

    fn gb(bytes: u64) -> f64 {
        bytes as f64 / f64::from(1u32 << 30)
    }

    fn render_row([rw, rh, ow, oh]: [u32; 4]) -> Row {
        line("Render", format!("{rw}x{rh} > {ow}x{oh}"), Tone::Value)
    }

    fn cpu_rows((own, pc, busiest): super::CpuPercentages) -> [Row; 2] {
        let tone = if pc >= 90.0 { Tone::Fixed } else { Tone::Value };
        let thread = match busiest {
            Some(busiest) => {
                let tone = if busiest >= 90.0 { Tone::Fixed } else { Tone::Value };
                line("busiest thread", format!("{busiest:.0}%"), tone)
            }
            None => line("busiest thread", "-", Tone::Dim),
        };
        [line("CPU", format!("{own:.0}%  PC {pc:.0}%"), tone), thread]
    }

    fn vram_rows(used: u64, target: Option<u64>, budget: u64) -> [Row; 2] {
        let tone = if used > budget { Tone::Fixed } else { Tone::Value };
        let used = gb(used);
        let usage = match target.map(gb) {
            Some(target) => {
                // Keep both figures within four columns, even on cards over 99 GB.
                let precision = usize::from(used.max(target) < 99.95);
                format!("used {used:.precision$}  target {target:.precision$} GB")
            }
            None => format!("used {used:.1} GB"),
        };
        [line("VRAM", usage, tone), line("DXGI budget", format!("{:.1} GB", gb(budget)), Tone::Value)]
    }

    /// A size as the pools' rows give it: GB with a decimal from 1 GB on,
    /// else MB.
    fn size(bytes: u64) -> String {
        if bytes >= 1 << 30 { format!("{:.1} GB", gb(bytes)) } else { format!("{} MB", bytes >> 20) }
    }

    /// A pool's colour, distinct from the others' on the panel's dark
    /// ground.
    fn colour(pool: Pool) -> [u8; 3] {
        match pool {
            Pool::Streamed => [86, 156, 255],
            Pool::Textures => [255, 146, 72],
            Pool::Copies => [96, 206, 124],
            Pool::FedHeap => [236, 206, 76],
            Pool::Geometry => [184, 124, 255],
            Pool::RayTracing => [255, 98, 124],
            Pool::Bind => [80, 214, 214],
            Pool::FrameGen => [244, 124, 206],
            Pool::Sharpen => [140, 232, 176],
            Pool::RayReconstruction => [129, 140, 248],
            Pool::Upload => [168, 196, 92],
            Pool::ReadBack => [204, 164, 126],
            Pool::Diagnostics => [164, 164, 196],
            Pool::AliasPool => [226, 232, 120],
        }
    }

    fn pool_name(pool: Pool) -> &'static str {
        let key = match pool {
            Pool::Streamed => "pool.streamed",
            Pool::Textures => "pool.textures",
            Pool::Copies => "pool.copies",
            Pool::FedHeap => "pool.fed_heap",
            Pool::Geometry => "pool.geometry",
            Pool::RayTracing => "pool.ray_tracing",
            Pool::Bind => "pool.bind",
            Pool::FrameGen => "pool.frame_gen",
            Pool::Sharpen => "pool.sharpen",
            Pool::RayReconstruction => return larp_core::i18n::translate("ray reconstruction").unwrap_or("ray reconstruction"),
            Pool::Upload => "pool.upload",
            Pool::ReadBack => "pool.read_back",
            Pool::Diagnostics => "pool.diagnostics",
            Pool::AliasPool => "pool.alias_pool",
        };
        larp_core::i18n::text(key)
    }

    /// The rate frame generation presents at, in the head.
    const GENERATED: [u8; 3] = [132, 204, 148];

    /// The free space of the layer's heaps, what is under [`ROW_LEAST`]
    /// together, and the card's memory no pool names.
    const FREE: [u8; 3] = [112, 132, 162];
    const OTHER: [u8; 3] = [136, 140, 150];
    const UNNAMED: [u8; 3] = [84, 92, 110];

    /// A pool with less than this on the card has no row of its own.
    const ROW_LEAST: u64 = 64 << 20;

    /// The card's memory by the layer's pools, under the `VRAM` row: a bar
    /// of the pools and the free space of the layer's heaps stacked,
    /// largest first, and the memory no pool names after them, on a scale
    /// whose whole width is the larger of `budget` and `used` (or of what
    /// the pools hold), with a mark at the budget; then, largest first, a
    /// row for each of these of [`ROW_LEAST`] or more, its name in its
    /// colour and its size, with a bar of its share of the same scale
    /// under it; the smaller ones, whatever they are, in one row.
    fn memory(rows: &mut Vec<Row>, budget: u64, used: u64) {
        let a = crate::hostmem::now();
        let mut parts: Vec<(&str, u64, [u8; 3])> =
            a.largest(Place::Card).into_iter().map(|(p, bytes)| (pool_name(p), bytes, colour(p))).collect();
        if a.free[Place::Card as usize] > 0 {
            parts.push((larp_core::i18n::text("perf.heaps_free"), a.free[Place::Card as usize], FREE));
        }
        parts.sort_by_key(|&(_, bytes, _)| std::cmp::Reverse(bytes));
        let named = a.total(Place::Card);
        let unnamed = used.saturating_sub(named);
        let scale = budget.max(used).max(named).max(1);
        let share = |bytes: u64| (u128::from(bytes) * u128::from(u16::MAX) / u128::from(scale)) as u16;
        let meter = |parts: Vec<(u16, [u8; 3])>, mark: Option<u16>, thick: u8| Row {
            band: Band::Meter { parts, mark, thick },
            spans: Vec::new(),
        };
        let stacked = parts.iter().map(|&(_, bytes, c)| (share(bytes), c)).chain([(share(unnamed), UNNAMED)]).collect();
        rows.push(meter(stacked, Some(share(budget)), 4));
        if unnamed > 0 {
            let at = parts.iter().position(|p| p.1 < unnamed).unwrap_or(parts.len());
            parts.insert(at, (larp_core::i18n::text("perf.unnamed_vram"), unnamed, UNNAMED));
        }
        let small: u64 = parts.iter().filter(|p| p.1 < ROW_LEAST).map(|p| p.1).sum();
        parts.retain(|p| p.1 >= ROW_LEAST);
        if small > 0 {
            parts.push((larp_core::i18n::text("perf.smaller_pools"), small, OTHER));
        }
        for (name, bytes, c) in parts {
            // The remainder's name in the panel's dim tone: its colour is
            // dimmer, as its bar's place is.
            let tone = if c == UNNAMED { Tone::Dim } else { Tone::Rgb(c) };
            let spans = vec![span(0, name, tone), right(size(bytes), Tone::Text)];
            rows.push(Row { band: Band::Plain, spans });
            rows.push(meter(vec![(share(bytes), c)], None, 2));
        }
    }

    impl Sampler {
        fn rates(&self) -> Option<Rates> {
            let presented_fps = self.presents.fps(crate::dlssfg::generated_each() > 0);
            let (mut n, mut sum) = (0u32, 0.0f32);
            for &ms in self.times.iter().rev() {
                if sum >= RATE_OVER_MS {
                    break;
                }
                (n, sum) = (n + 1, sum + ms);
            }
            (sum > 0.0).then(|| Rates {
                fps: n as f32 * 1000.0 / sum,
                frame_ms: sum / n as f32,
                presented_fps,
            })
        }

        fn mini_panel(&self) -> Option<Panel> {
            let rates = self.rates()?;
            let shown = if let Some(sdk) = &self.presents.xefg {
                let rate = rates.presented_fps.map_or_else(String::new, |fps| format!("  XeFG {fps:.0}"));
                format!("{rate}  SDK {}", sdk_frames(sdk.last))
            } else {
                rates.presented_fps.map_or_else(String::new, |fps| format!("  FG {fps:.0}"))
            };
            let low = frame_lows(self.minute.iter().copied()).map_or_else(String::new, |[ms, _, _]| {
                let label = larp_core::i18n::text("perf.1pct_low");
                format!("  {label} {:.0}", 1000.0 / ms.max(0.001))
            });
            let text = format!("{:.0} FPS{shown}  {:.1} ms{low}", rates.fps, rates.frame_ms);
            Some(Panel {
                columns: larp_core::i18n::display_width(&text) as u16,
                rows: vec![Row { band: Band::Plain, spans: vec![span(0, text, Tone::Value)] }],
            })
        }

        fn panel(&self) -> Panel {
            if Size::of(self.toggles) == Size::Simple {
                return self.mini_panel().unwrap_or_else(|| Panel { columns: COLUMNS, rows: Vec::new() });
            }
            // The title's rate and frame time, with the measured present rate
            // in brackets while frame generation runs.
            let longest = self.times.iter().copied().fold(0.0f32, f32::max);
            let mut head = Vec::new();
            if let Some(rates) = self.rates() {
                let rate = format!("{:.0}", rates.fps);
                let mut after = rate.chars().count() as u16 * 2 + 1;
                head.push(span(0, rate, Tone::Heading));
                if let Some(shown) = rates.presented_fps {
                    let shown = format!("({shown:.0})");
                    let width = shown.chars().count() as u16;
                    head.push(span(after, shown, Tone::Rgb(GENERATED)));
                    after += width + 1;
                }
                head.push(span(after, "fps", Tone::Dim));
                head.push(right(format!("{:.1} ms", rates.frame_ms), Tone::Value));
            } else {
                head.push(span(0, "-", Tone::Dim));
                head.push(span(3, "fps", Tone::Dim));
            }
            let mut rows = vec![Row { band: Band::Head, spans: head }];
            if let Some(sdk) = &self.presents.xefg {
                rows.push(line(
                    larp_core::i18n::text("perf.xefg_frames"),
                    sdk_frames(sdk.last),
                    Tone::Value,
                ));
            }
            // The frames' times, a bar each, the top of the graph the
            // longest (at least 33.3 ms, a frame at 30 fps); one more than
            // half again as long as the median is a hitch.
            let mut sorted: Vec<f32> = self.times.iter().copied().collect();
            sorted.sort_by(f32::total_cmp);
            let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
            let top = longest.max(1000.0 / 30.0);
            let bars = self
                .times
                .iter()
                .map(|&ms| {
                    let tone = if ms > 1.5 * median { Tone::Fixed } else { Tone::Value };
                    ((ms / top * 255.0).clamp(0.0, 255.0) as u8, tone)
                })
                .collect();
            rows.push(Row {
                band: Band::Bars(bars),
                spans: Vec::new(),
            });
            // Keep the original head, XeFG row and graph together; the
            // upstream dispatch sizes use the same detailed-panel rows.
            if let Some(sizes) = crate::dlss::dispatch_sizes() {
                rows.push(render_row(sizes));
            }
            // The last minute's frames: the slowest hundredth and the
            // slowest thousandth of them, each as the mean of those
            // frames' times (at least one frame), and the longest.
            if let Some([one, tenth, worst]) = frame_lows(self.minute.iter().copied()) {
                rows.push(line(larp_core::i18n::text("perf.1pct_low"), rate_and_time(one), Tone::Value));
                rows.push(line(larp_core::i18n::text("perf.01pct_low"), rate_and_time(tenth), Tone::Value));
                rows.push(line(larp_core::i18n::text("perf.longest"), rate_and_time(worst), Tone::Dim));
            } else {
                for key in ["perf.1pct_low", "perf.01pct_low", "perf.longest"] {
                    rows.push(line(larp_core::i18n::text(key), "-", Tone::Dim));
                }
            }
            // The card's last second, from the frame line.
            let [busy, copied] = [&BUSY, &COPIED].map(|v| f32::from_bits(v.load(Ordering::Relaxed)));
            if !busy.is_nan() {
                rows.push(line("GPU", format!("{busy:.0}%  {copied:.0} MB/frame"), Tone::Value));
            }
            // The processors: this process's share of all of them, and the
            // whole PC's (near 100% the PC is the limit, not the card).
            if let Some(cpu) = super::cpu_percent() {
                rows.extend(cpu_rows(cpu));
            }
            // Memory: the process's private memory in the PC's physical
            // memory (`crate::host::private_resident`); the card's own memory in
            // use, the target the layer aims to stay under
            // (`crate::cardmem`) and the budget, then that memory by the
            // layer's pools ([`memory`]); and the PC's memory shared with
            // the card once it is used.
            rows.push(line("RAM", format!("{:.1} GB", gb(crate::host::private_resident())), Tone::Value));
            if let Some(g) = crate::host::host().and_then(|h| h.video_memory_groups()) {
                let target = crate::cardmem::figures().map(|f| f.target());
                rows.extend(vram_rows(g[0][1], target, g[0][0]));
                memory(&mut rows, g[0][0], g[0][1]);
                if g[1][1] >= 1 << 29 {
                    rows.push(line(
                        larp_core::i18n::text("perf.shared"),
                        format!("{:.1} / {:.1} GB", gb(g[1][1]), gb(g[1][0])),
                        if g[1][1] > g[1][0] { Tone::Fixed } else { Tone::Value },
                    ));
                }
            }
            if let Some(fw) = crate::framewarp::overlay_stats() {
                for (label, value, tone) in framewarp_rows(fw) {
                    rows.push(line(label, value, tone));
                }
            }
            // Host pipelines made and loaded so far; and, while any is being
            // made, those being made now and those queued behind them (the
            // queue's count holds both).
            let [made, loaded, making, waiting] = crate::pipeline::host_counts();
            rows.push(line(larp_core::i18n::text("perf.pipelines"), format!("{}", made + loaded), Tone::Value));
            if waiting > 0 {
                let queued = waiting.saturating_sub(making);
                rows.push(line(
                    larp_core::i18n::text("perf.compiling"),
                    larp_core::i18n::format("perf.compiling_detail", &[&making, &queued]),
                    Tone::Fixed,
                ));
            }
            Panel { columns: COLUMNS, rows }
        }
    }

    /// Formats compact Reflex 2 Frame Warp rows using the panel's palette.
    fn framewarp_rows(fw: crate::framewarp::OverlayStats) -> Vec<(&'static str, String, Tone)> {
        let mut out = Vec::with_capacity(2);
        if fw.missing_dll {
            out.push(("frame warp", "no latewarp DLL".into(), Tone::Fixed));
            return out;
        }
        if !fw.trusted {
            out.push(("frame warp", "calibrating".into(), Tone::Dim));
            return out;
        }
        if fw.backend == 0 && fw.warped_frames == 0 {
            out.push(("frame warp", "Reflex 2 ready".into(), Tone::Dim));
            return out;
        }
        out.push(("frame warp", "Reflex 2".into(), Tone::Rgb(GENERATED)));
        out.push(("input age", format!("{:.1} ms", fw.age_ms), Tone::Value));
        let gpu_ms = fw.gpu_us as f64 / 1000.0;
        out.push(("warp gpu", format!("{gpu_ms:.2} ms  {:.1} deg", fw.warp_deg), Tone::Value));
        out
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::framewarp::OverlayStats;

        fn sampled(size: Size) -> Sampler {
            let mut sampler = Sampler::new(size as u32, Instant::now());
            sampler.times.extend([10.0; 100]);
            sampler.minute.extend([10.0; 100]);
            sampler.minute_ms = 1000.0;
            sampler
        }

        fn write_bitmap(path: &std::path::Path, picture: &crate::overlay::Picture) {
            use std::io::Write;
            let pitch = (picture.width * 3 + 3) & !3;
            let bytes = pitch * picture.height;
            let mut header = [0u8; 54];
            header[..2].copy_from_slice(b"BM");
            header[2..6].copy_from_slice(&(54 + bytes).to_le_bytes());
            header[10..14].copy_from_slice(&54u32.to_le_bytes());
            header[14..18].copy_from_slice(&40u32.to_le_bytes());
            header[18..22].copy_from_slice(&picture.width.to_le_bytes());
            header[22..26].copy_from_slice(&picture.height.to_le_bytes());
            header[26..28].copy_from_slice(&1u16.to_le_bytes());
            header[28..30].copy_from_slice(&24u16.to_le_bytes());
            header[34..38].copy_from_slice(&bytes.to_le_bytes());
            let mut file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
            file.write_all(&header).unwrap();
            let mut row = vec![0u8; pitch as usize];
            for y in (0..picture.height).rev() {
                for x in 0..picture.width {
                    let [red, green, blue] = picture.pixels[(y * picture.width + x) as usize];
                    let offset = (x * 3) as usize;
                    row[offset..offset + 3].copy_from_slice(&[blue, green, red]);
                }
                file.write_all(&row).unwrap();
            }
            file.flush().unwrap();
        }

        fn write_png(path: &std::path::Path, picture: &crate::overlay::Picture) {
            fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], contents: &[u8]) {
                png.extend_from_slice(&(contents.len() as u32).to_be_bytes());
                png.extend_from_slice(kind);
                png.extend_from_slice(contents);
                let mut crc = u32::MAX;
                for byte in kind.iter().chain(contents) {
                    crc ^= u32::from(*byte);
                    for _ in 0..8 { crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1)); }
                }
                png.extend_from_slice(&(!crc).to_be_bytes());
            }
            let mut raw = Vec::new();
            for y in 0..picture.height {
                raw.push(0); // PNG's unfiltered RGBA row.
                for x in 0..picture.width {
                    let index = (y * picture.width + x) as usize;
                    let rgba = picture.rgba.as_ref().map_or_else(|| {
                        let [r, g, b] = picture.pixels[index];
                        [r, g, b, 255]
                    }, |pixels| pixels[index]);
                    raw.extend_from_slice(&rgba);
                }
            }
            // A zlib stream of stored DEFLATE blocks needs no extra dependency.
            let mut compressed = vec![0x78, 0x01];
            let chunks = raw.chunks(u16::MAX as usize);
            let count = chunks.len();
            for (index, bytes) in chunks.enumerate() {
                compressed.push(u8::from(index + 1 == count));
                let length = bytes.len() as u16;
                compressed.extend_from_slice(&length.to_le_bytes());
                compressed.extend_from_slice(&(!length).to_le_bytes());
                compressed.extend_from_slice(bytes);
            }
            let (mut a, mut b) = (1u32, 0u32);
            for byte in &raw { a = (a + u32::from(*byte)) % 65_521; b = (b + a) % 65_521; }
            compressed.extend_from_slice(&((b << 16) | a).to_be_bytes());
            let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
            let mut header = Vec::new();
            header.extend_from_slice(&picture.width.to_be_bytes());
            header.extend_from_slice(&picture.height.to_be_bytes());
            header.extend_from_slice(&[8, 6, 0, 0, 0]);
            chunk(&mut png, b"IHDR", &header);
            chunk(&mut png, b"IDAT", &compressed);
            chunk(&mut png, b"IEND", &[]);
            std::fs::write(path, png).unwrap();
        }

        #[test]
        #[ignore = "exports the original F9 miniature and detailed panel for visual inspection"]
        fn export_original_f9_previews() {
            larp_core::i18n::initialize(None);
            let output = std::env::var_os("LARP_F9_PREVIEW_DIR").map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/codex-verification"));
            std::fs::create_dir_all(&output).unwrap();
            let start = Instant::now();
            for (size, name) in [(Size::Simple, "mini"), (Size::Full, "detailed")] {
                let mut sampler = sampled(size);
                sampler.presents.record_xefg(Some(2));
                sampler.presents.sample(start, 1, true);
                for _ in 0..100 { sampler.presents.record_xefg(Some(2)); }
                sampler.presents.sample(start + Duration::from_secs(1), 101, true);
                let panel = sampler.panel();
                let panel = if size == Size::Full { panel.fit(COLUMNS) } else { panel };
                let picture = crate::overlay::corner_raster(&panel, crate::overlay::Look::corner(1.0));
                if size == Size::Simple {
                    let rgba = picture.rgba.as_ref().expect("miniature uses alpha blending");
                    assert_eq!(rgba[0][3], 128);
                    assert!(rgba.iter().any(|pixel| pixel[3] == 255));
                } else {
                    assert!(picture.rgba.is_none(), "detailed panel stays opaque");
                }
                let path = output.join(format!("f9-preview-{name}.bmp"));
                write_bitmap(&path, &picture);
                write_png(&output.join(format!("f9-preview-{name}.png")), &picture);
                println!("{}: {}x{}", path.display(), picture.width, picture.height);
                std::fs::write(output.join(format!("f9-preview-{name}.txt")), format!("{panel:#?}\n")).unwrap();
            }
        }

        #[test]
        fn miniature_matches_the_original_single_line_and_real_sdk_count() {
            let mut sampler = sampled(Size::Simple);
            sampler.presents.record_xefg(Some(0));
            let panel = sampler.panel();
            assert_eq!(panel.rows.len(), 1);
            assert_eq!(panel.rows[0].band, Band::Plain);
            let text = &panel.rows[0].spans[0].text;
            assert!(text.starts_with("100 FPS  SDK 0  10.0 ms"), "{text}");
            assert!(text.contains(larp_core::i18n::text("perf.1pct_low")), "{text}");
            assert_eq!(panel.columns, larp_core::i18n::display_width(text) as u16);
            sampler.presents.record_xefg(None);
            assert!(sampler.panel().rows[0].spans[0].text.contains("SDK -"));
        }

        #[test]
        fn detailed_panel_restores_original_graph_rows_and_pool_palette() {
            let mut sampler = sampled(Size::Full);
            sampler.presents.record_xefg(Some(2));
            let panel = sampler.panel();
            assert_eq!(panel.columns, COLUMNS);
            assert_eq!(panel.rows[0].band, Band::Head);
            assert_eq!(panel.rows[1].spans[0].text, larp_core::i18n::text("perf.xefg_frames"));
            assert_eq!(panel.rows[1].spans[1].text, "2");
            assert!(matches!(&panel.rows[2].band, Band::Bars(bars) if bars.len() == 100));
            for key in ["perf.1pct_low", "perf.01pct_low", "perf.longest", "perf.pipelines"] {
                assert!(panel.rows.iter().any(|row| row.spans.first().is_some_and(|span| span.text == larp_core::i18n::text(key))));
            }
            assert_eq!(colour(Pool::Streamed), [86, 156, 255]);
            assert_eq!(colour(Pool::Textures), [255, 146, 72]);
            assert_eq!(pool_name(Pool::Streamed), larp_core::i18n::text("pool.streamed"));
            assert_eq!(GENERATED, [132, 204, 148]);
            assert_eq!((FREE, OTHER, UNNAMED), ([112, 132, 162], [136, 140, 150], [84, 92, 110]));
        }

        #[test]
        fn upstream_telemetry_keeps_unknown_threads_unknown_and_fits_original_rows() {
            let cpu = cpu_rows((21.0, 65.0, None));
            assert_eq!(cpu[1], line("busiest thread", "-", Tone::Dim));
            let cpu = cpu_rows((21.0, 95.0, Some(96.0)));
            assert_eq!(cpu[0], line("CPU", "21%  PC 95%", Tone::Fixed));
            assert_eq!(cpu[1], line("busiest thread", "96%", Tone::Fixed));

            let mut panel = sampled(Size::Full).panel();
            panel.rows.push(render_row([1920, 1080, 3840, 2160]));
            panel.rows.extend(cpu);
            panel.rows.extend(vram_rows(10 << 30, Some(8 << 30), 12 << 30));
            for (label, value, tone) in framewarp_rows(OverlayStats {
                backend: 1, missing_dll: false, trusted: true, gpu_us: 120,
                age_ms: 21.6, warp_deg: 1.4, warped_frames: 100,
            }) {
                panel.rows.push(line(label, value, tone));
            }
            panel = panel.fit(COLUMNS);
            for row in &panel.rows {
                if let [label, value] = row.spans.as_slice()
                    && label.column == 0 && value.column > 0
                {
                    assert!(larp_core::i18n::display_width(&label.text) < usize::from(value.column));
                    assert_eq!(usize::from(value.column) + larp_core::i18n::display_width(&value.text), usize::from(panel.columns));
                }
            }
            for (width, height, scale) in [(1280, 720, 0.75), (1920, 1080, 1.0)] {
                let picture = crate::overlay::corner_raster(&panel, crate::overlay::Look::corner(scale));
                assert!(picture.width < width && picture.height < height);
                assert!(picture.rgba.is_none(), "the original detailed panel stays opaque");
            }
        }

        #[test]
        fn xefg_output_rate_counts_each_sdk_present_including_pauses() {
            let start = Instant::now();
            let mut counts = PresentCounts::default();
            counts.record_xefg(Some(2));
            counts.sample(start, 1, true);
            for shown in [2, 1, 0, 2] {
                counts.record_xefg(Some(shown));
            }
            counts.sample(start + Duration::from_secs(1), 5, true);
            assert_eq!(counts.fps(false), Some(5.0));
            assert_eq!(counts.xefg.as_ref().unwrap().total, 7);
        }

        #[test]
        fn unknown_xefg_counts_and_source_changes_restart_the_rate_window() {
            let start = Instant::now();
            let mut counts = PresentCounts::default();
            counts.record_xefg(Some(2));
            counts.sample(start, 1, true);
            counts.record_xefg(None);
            counts.sample(start + Duration::from_secs(1), 2, true);
            assert_eq!(counts.fps(false), None);
            counts.record_xefg(Some(1));
            counts.sample(start + Duration::from_secs(2), 3, true);
            assert_eq!(counts.fps(false), None);
            counts.record_xefg(Some(2));
            counts.sample(start + Duration::from_secs(3), 4, true);
            assert_eq!(counts.fps(false), Some(2.0));
            counts.sample(start + Duration::from_secs(4), 5, false);
            assert_eq!(counts.fps(true), None);
            counts.sample(start + Duration::from_secs(5), 6, false);
            assert_eq!(counts.fps(true), Some(1.0));
            assert_eq!(counts.fps(false), None);
        }

        #[test]
        fn vram_rows_distinguish_target_from_dxgi_budget() {
            let rows = vram_rows(10 << 30, Some(8 << 30), 9 << 30);
            assert_eq!(rows[0], line("VRAM", "used 10.0  target 8.0 GB", Tone::Fixed));
            assert_eq!(rows[1], line("DXGI budget", "9.0 GB", Tone::Value));
            let rows = vram_rows(9 << 30, Some(8 << 30), 9 << 30);
            assert_eq!(rows[0].spans[1].tone, Tone::Value);
            let rows = vram_rows(8 << 30, None, 9 << 30);
            assert_eq!(rows[0], line("VRAM", "used 8.0 GB", Tone::Value));
        }

        #[test]
        fn vram_rows_fit_columns() {
            for capacity in [96u64, 128, 192] {
                for row in vram_rows(capacity << 30, Some((capacity - 6) << 30), (capacity - 1) << 30) {
                    let value = &row.spans[1];
                    assert!(row.spans[0].text.len() < value.column as usize);
                    assert_eq!(value.column as usize + value.text.len(), COLUMNS as usize);
                }
            }
        }

        #[test]
        fn framewarp_overlay_rows_fit_columns() {
            let cases = [
                OverlayStats {
                    backend: 0,
                    missing_dll: true,
                    trusted: false,
                    gpu_us: 0,
                    age_ms: 0.0,
                    warp_deg: 0.0,
                    warped_frames: 0,
                },
                OverlayStats {
                    backend: 0,
                    missing_dll: false,
                    trusted: false,
                    gpu_us: 0,
                    age_ms: 0.0,
                    warp_deg: 0.0,
                    warped_frames: 0,
                },
                OverlayStats {
                    backend: 1,
                    missing_dll: false,
                    trusted: true,
                    gpu_us: 120,
                    age_ms: 21.6,
                    warp_deg: 1.4,
                    warped_frames: 100,
                },
            ];
            for stats in cases {
                for (label, value, _) in framewarp_rows(stats) {
                    assert!(
                        label.len() + 1 + value.len() <= COLUMNS as usize,
                        "row too wide: '{label}' + '{value}' > {COLUMNS}"
                    );
                }
            }
        }
    }
}
