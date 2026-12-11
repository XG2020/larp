//! The performance panel, in the output's top left corner
//! ([`super::show_in_corner`]): the title's frame rate and frame time over
//! the last second (with the rate frame generation presents at, while it
//! runs, in brackets after the title's), the last XeFG SDK present count
//! when XeFG is selected, and a graph of the last frames'
//! times, the same pair
//! for the slowest hundredth and thousandth of the last minute's frames and
//! for its longest frame, how busy the card is and what a frame copies, the
//! process's and the card's memory (the card's as use / the limit of the
//! kept textures / budget), what of the card's memory each of the layer's
//! pools holds (`crate::hostmem`), and the host pipelines made and being
//! made. F9 cycles hidden, a single-line miniature and the detailed panel.
//! At startup `LARP_PERF_OVERLAY=1` shows the detailed panel and
//! `LARP_PERF_OVERLAY=mini` shows the miniature. The settings menu, in the
//! middle, shows beside it.
//!
//! Hidden, a present reads one atomic here. Shown, each of the title's
//! frames at the host's present notes its time ([`frame`]), and four times a
//! second the panel is made anew from counts kept elsewhere: atomics, the
//! frame line's per-second figures ([`second`]) and the system's memory
//! queries; no lock of the submission path is taken.

use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
enum Mode {
    Off = 0,
    Mini = 1,
    Detailed = 2,
}

impl Mode {
    fn from_startup(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "" | "0" | "off" => Self::Off,
            "mini" | "small" => Self::Mini,
            _ => Self::Detailed,
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Off => Self::Mini,
            Self::Mini => Self::Detailed,
            Self::Detailed => Self::Off,
        }
    }
}

const UNREAD: u8 = u8::MAX;
static MODE: AtomicU8 = AtomicU8::new(UNREAD);

fn mode() -> Mode {
    let mut current = MODE.load(Ordering::Acquire);
    if current == UNREAD {
        let start = Mode::from_startup(&std::env::var("LARP_PERF_OVERLAY").unwrap_or_default());
        current = MODE
            .compare_exchange(UNREAD, start as u8, Ordering::AcqRel, Ordering::Acquire)
            .map_or_else(|current| current, |_| start as u8);
    }
    match current {
        1 => Mode::Mini,
        2 => Mode::Detailed,
        _ => Mode::Off,
    }
}

/// Cycles from hidden to miniature to detailed, then hides the panel.
pub fn toggle() {
    // Under the sampler's lock, so that a panel being made as it is hidden
    // is not shown after.
    let mut sampler = sampler::lock();
    let next = mode().next();
    MODE.store(next as u8, Ordering::Release);
    if next == Mode::Off {
        *sampler = None;
        super::hide_corner();
    }
}

/// Swap chain presents so far, on either path (the title's frames, and
/// frame generation's own with them).
static PRESENTS: AtomicU64 = AtomicU64::new(0);

/// A swap chain present was made.
pub(crate) fn presented() {
    PRESENTS.fetch_add(1, Ordering::Relaxed);
}

/// The source for a title frame's displayed frame count.
#[derive(Clone, Copy)]
pub(crate) enum Present {
    Application,
    XeFg(Option<u32>),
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

pub(crate) use sampler::frame;

/// Mean duration of the slowest 1% and 0.1% of frames, then the longest frame.
fn frame_lows(times: impl ExactSizeIterator<Item = f32>) -> Option<[f32; 3]> {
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

mod sampler {
    use std::collections::VecDeque;
    use std::sync::{Mutex, MutexGuard};
    use std::time::{Duration, Instant};

    use super::super::{Band, Panel, Row, Span, Tone};
    use crate::hostmem::{Place, Pool};
    use super::{BUSY, COPIED, Mode, Ordering, PRESENTS, Present, frame_lows, mode};

    /// The panel's width in characters with English labels: its values are
    /// laid against it, and [`Panel::fit`] widens the panel when a
    /// translated label needs more. The graph has a bar for each three
    /// pixels of the width before scaling ([`graph`] frames).
    const COLUMNS: u16 = 30;
    /// The frames the graph has bars for at a panel `columns` wide.
    fn graph(columns: u16) -> usize {
        usize::from(columns) * 4
    }
    /// How often the panel is made anew.
    const REFRESH: Duration = Duration::from_millis(250);
    /// The frames the rate and the time are of: the last second's.
    const RATE_OVER_MS: f32 = 1000.0;
    /// The frames the lows and the longest frame are of: the last minute's.
    const LOWS_OVER_MS: f32 = 60_000.0;
    /// Wait for enough frame time before first showing the miniature.
    const MINI_WARMUP_MS: f32 = 100.0;
    /// The samples of the presents' count the presented rate is over (the
    /// last second's, at [`REFRESH`]).
    const PRESENT_SAMPLES: usize = 5;

    /// What the panel is made from, kept while it shows.
    pub(super) struct Sampler {
        last: Instant,
        /// The last frames' times, milliseconds, oldest first.
        times: VecDeque<f32>,
        /// The times of the last [`LOWS_OVER_MS`] of frames, oldest first,
        /// and their sum.
        minute: VecDeque<f32>,
        minute_ms: f32,
        refreshed: Option<Instant>,
        presents: PresentCounts,
        /// The widest the panel was made while it shows: it does not
        /// narrow again as a row comes and goes or a figure loses a digit,
        /// which would move every value at the refresh.
        columns: u16,
    }

    struct Rates {
        fps: f32,
        frame_ms: f32,
        presented_fps: Option<f64>,
    }

    #[derive(Default)]
    struct PresentCounts {
        /// The selected source's count at the last refreshes, oldest first.
        samples: VecDeque<(Instant, u64)>,
        xefg: Option<XeFgCounts>,
    }

    #[derive(Default)]
    struct XeFgCounts {
        last: Option<u32>,
        total: u64,
    }

    impl PresentCounts {
        fn record(&mut self, present: Present) {
            match present {
                Present::Application => {
                    if self.xefg.take().is_some() {
                        self.samples.clear();
                    }
                }
                Present::XeFg(last) => {
                    if self.xefg.is_none() || last.is_none() {
                        // Start a new sample window after changing sources or
                        // a present for which the SDK count is unknown.
                        self.samples.clear();
                    }
                    let sdk = self.xefg.get_or_insert_with(XeFgCounts::default);
                    sdk.last = last;
                    sdk.total += u64::from(last.unwrap_or(0));
                }
            }
        }

        fn sample(&mut self, now: Instant, application: u64) {
            let count = match &self.xefg {
                Some(sdk) if sdk.last.is_none() => return,
                Some(sdk) => sdk.total,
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

    static SAMPLER: Mutex<Option<Sampler>> = Mutex::new(None);

    pub(super) fn lock() -> MutexGuard<'static, Option<Sampler>> {
        SAMPLER.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// One of the title's frames reached the host's present (on either
    /// path).
    pub(crate) fn frame(present: Present) {
        if mode() == Mode::Off {
            return;
        }
        let mut held = lock();
        let mode = mode();
        if mode == Mode::Off {
            return;
        }
        let now = Instant::now();
        let s = held.get_or_insert_with(|| Sampler {
            last: now,
            times: VecDeque::with_capacity(graph(COLUMNS) + 1),
            minute: VecDeque::new(),
            minute_ms: 0.0,
            refreshed: None,
            presents: PresentCounts::default(),
            columns: COLUMNS,
        });
        s.presents.record(present);
        if now > s.last {
            let ms = now.duration_since(s.last).as_secs_f32() * 1000.0;
            s.times.push_back(ms);
            while s.times.len() > graph(s.columns) {
                s.times.pop_front();
            }
            s.minute.push_back(ms);
            s.minute_ms += ms;
            while s.minute.len() > 1 && s.minute_ms - s.minute[0] >= LOWS_OVER_MS {
                s.minute_ms -= s.minute.pop_front().unwrap_or(0.0);
            }
        }
        s.last = now;
        if mode == Mode::Mini && s.minute_ms < MINI_WARMUP_MS {
            return;
        }
        if s.refreshed.is_some_and(|at| now.duration_since(at) < REFRESH) {
            return;
        }
        s.refreshed = Some(now);
        s.presents.sample(now, PRESENTS.load(Ordering::Relaxed));
        let panel = if mode == Mode::Mini {
            let Some(panel) = s.mini_panel() else { return };
            panel
        } else {
            let panel = s.panel().fit(s.columns);
            s.columns = panel.columns;
            panel
        };
        super::super::show_in_corner(panel);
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
            Pool::Upload => [168, 196, 92],
            Pool::ReadBack => [204, 164, 126],
            Pool::Diagnostics => [164, 164, 196],
            Pool::AliasPool => [226, 232, 120],
        }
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
            a.largest(Place::Card).into_iter().map(|(p, bytes)| (p.name(), bytes, colour(p))).collect();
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
            // Memory: the process's private memory in the PC's physical
            // memory (`crate::host::private_resident`); the card's own memory in
            // use, the target the layer aims to stay under
            // (`crate::cardmem`) and the budget, then that memory by the
            // layer's pools ([`memory`]); and the PC's memory shared with
            // the card once it is used.
            rows.push(line("RAM", format!("{:.1} GB", gb(crate::host::private_resident())), Tone::Value));
            if let Some(g) = crate::host::host().and_then(|h| h.video_memory_groups()) {
                let over = |group: [u64; 4]| if group[1] > group[0] { Tone::Fixed } else { Tone::Value };
                let target = crate::cardmem::figures().map_or(g[0][0], |f| f.target());
                rows.push(line("VRAM", format!("{:.1} / {:.1} / {:.1} GB", gb(g[0][1]), gb(target), gb(g[0][0])), over(g[0])));
                memory(&mut rows, g[0][0], g[0][1]);
                if g[1][1] >= 1 << 29 {
                    rows.push(line(
                        larp_core::i18n::text("perf.shared"),
                        format!("{:.1} / {:.1} GB", gb(g[1][1]), gb(g[1][0])),
                        over(g[1]),
                    ));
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

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn sdk_fps_uses_each_reported_frame_instead_of_the_application_count() {
            let start = Instant::now();
            let mut counts = PresentCounts::default();
            counts.record(Present::XeFg(Some(1)));
            counts.sample(start, 100);
            counts.record(Present::XeFg(Some(2)));
            counts.record(Present::XeFg(Some(1)));
            counts.record(Present::XeFg(Some(2)));
            counts.sample(start + Duration::from_secs(1), 103);
            assert_eq!(counts.fps(false), Some(5.0));
            assert_eq!(counts.xefg.as_ref().unwrap().last, Some(2));
            counts.record(Present::XeFg(Some(1)));
            assert_eq!(sdk_frames(counts.xefg.as_ref().unwrap().last), "1");
        }

        #[test]
        fn missing_sdk_counts_and_backend_changes_start_new_rate_samples() {
            let start = Instant::now();
            let mut counts = PresentCounts::default();
            counts.record(Present::XeFg(Some(2)));
            counts.sample(start, 100);
            counts.record(Present::XeFg(None));
            counts.sample(start + Duration::from_secs(1), 101);
            assert_eq!(sdk_frames(counts.xefg.as_ref().unwrap().last), "-");
            assert_eq!(counts.fps(false), None);
            counts.record(Present::XeFg(Some(0)));
            counts.sample(start + Duration::from_secs(2), 102);
            assert_eq!(sdk_frames(counts.xefg.as_ref().unwrap().last), "0");
            assert_eq!(counts.fps(false), None);
            counts.record(Present::XeFg(Some(1)));
            counts.sample(start + Duration::from_secs(3), 103);
            assert_eq!(counts.fps(false), Some(1.0));
            counts.record(Present::Application);
            assert!(counts.xefg.is_none());
            counts.sample(start + Duration::from_secs(4), 104);
            assert_eq!(counts.fps(true), None);
            counts.sample(start + Duration::from_secs(5), 106);
            assert_eq!(counts.fps(true), Some(2.0));
            assert_eq!(counts.fps(false), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Mode, frame_lows};

    #[test]
    fn startup_switch_keeps_its_meaning_and_f9_cycles_three_modes() {
        assert_eq!(Mode::from_startup("0"), Mode::Off);
        assert_eq!(Mode::from_startup(" off "), Mode::Off);
        assert_eq!(Mode::from_startup("1"), Mode::Detailed);
        assert_eq!(Mode::from_startup("medium"), Mode::Detailed);
        assert_eq!(Mode::from_startup(" Mini "), Mode::Mini);
        assert_eq!(Mode::from_startup("small"), Mode::Mini);
        assert_eq!(Mode::Off.next(), Mode::Mini);
        assert_eq!(Mode::Mini.next(), Mode::Detailed);
        assert_eq!(Mode::Detailed.next(), Mode::Off);
    }

    #[test]
    fn low_rates_wait_for_100_frames_and_average_the_slow_tail() {
        assert_eq!(frame_lows([10.0; 99].into_iter()), None);
        assert_eq!(frame_lows([10.0; 100].into_iter()), Some([10.0; 3]));
        let mut times = [10.0; 200];
        times[199] = 90.0;
        assert_eq!(frame_lows(times.into_iter()), Some([50.0, 90.0, 90.0]));
    }
}
