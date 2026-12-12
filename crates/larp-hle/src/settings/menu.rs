//! The settings menu over the game: toggled with F10, driven by a pad's
//! d-pad or left stick, A and B and the shoulders, or by the keyboard's
//! arrows, Enter, Escape, Tab and the page keys (`crate::modules::gameinput`
//! gives the buttons held at each of its polls). While it is open, and
//! until everything is let go after it closes, the title is given no pad
//! or keyboard input. Drawn by `larp_gpu::overlay`.

use std::time::{Duration, Instant};
use larp_core::i18n::{format as message, text as t};

use larp_game::settings::{Page, Target, When};
use larp_gpu::overlay::{self, Band, Panel, Row, Span, Tone};

use crate::modules::gameinput::mnk;
use crate::vehicle::AutoCenterMode;

use super::{Pick, QUEUED, State, file, save, state};

/// The menu's actions, as bits of what is held.
pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const LEFT: u32 = 4;
pub const RIGHT: u32 = 8;
pub const CONFIRM: u32 = 0x10;
pub const BACK: u32 = 0x20;
pub const PREV_PAGE: u32 = 0x40;
pub const NEXT_PAGE: u32 = 0x80;
pub const TOGGLE: u32 = 0x100;
/// F7 switches the `first_person` option even when the menu is closed.
pub const FIRST_PERSON: u32 = 0x200;
pub const RESET: u32 = 0x400;
pub const RESET_ALL: u32 = 0x800;
const STYLE: u32 = 0x1000;

const DIRECTIONS: u32 = UP | DOWN | LEFT | RIGHT;
/// A direction held repeats after this, then this often.
const REPEAT_AFTER: Duration = Duration::from_millis(350);
const REPEAT_EVERY: Duration = Duration::from_millis(90);
const SWALLOW_MAX: Duration = Duration::from_secs(2);

const COLUMNS: u16 = 76;
/// Options shown at once; the list scrolls past them.
const VISIBLE: usize = 14;
const LABEL_AT: u16 = 2;
const VALUE_AT: u16 = 34;
const WHEN_AT: u16 = 60;
/// Rows of the selected option's description.
const ABOUT_ROWS: usize = 2;
/// Rows of when its change takes effect.
const EFFECT_ROWS: usize = 2;

const PAGES: [Page; 2] = [Page::Picture, Page::Untested];
const CONTROLS_PAGE: usize = 1;
const PAGE_COUNT: usize = 3;
const TAB_PICTURE: usize = 0;
const TAB_CONTROLS: usize = 1;

const AIM_SENS_STEPS: &[f32] = &[
    0.0004, 0.0006, 0.0008, 0.0010, 0.0012, 0.0015, 0.0018, 0.0022, 0.0026, 0.0030, 0.0040, 0.0050,
    0.0060,
];

const STICK_SENS_STEPS: &[f32] = &[0.045, 0.075, 0.100, 0.135, 0.175, 0.220, 0.280, 0.350];

#[derive(Clone, Copy, Debug)]
enum ControlRow {
    AimSensitivity,
    StickSensitivity,
    InvertY,
    SprintMode,
    KeyboardDriving,
    VehicleAutoCenter,
    NativeActions,
    WheelWeaponSwitch,
    PromptStyle,
    Bind(usize),
    ResetDefaults,
}

fn control_rows() -> Vec<ControlRow> {
    let mut rows = vec![
        ControlRow::AimSensitivity,
        ControlRow::StickSensitivity,
        ControlRow::InvertY,
        ControlRow::SprintMode,
        ControlRow::KeyboardDriving,
        ControlRow::VehicleAutoCenter,
        ControlRow::NativeActions,
        ControlRow::WheelWeaponSwitch,
        ControlRow::PromptStyle,
    ];
    for i in 0..mnk::CONTROLS.len() {
        rows.push(ControlRow::Bind(i));
    }
    rows.push(ControlRow::ResetDefaults);
    rows
}
pub(super) fn look_control_count(i: usize) -> usize { control_choice_count(control_rows()[i]) }
pub(super) fn look_control_current(i: usize) -> usize { control_current_idx(control_rows()[i]) }
pub(super) fn look_control_set(s: &mut State, i: usize, to: usize) { apply_control_choice(s, control_rows()[i], to); }
pub(super) fn look_control_view(i: usize) -> (String, String, Vec<String>, String, Vec<String>, bool, bool) {
    let row = control_rows()[i];
    let (label, value, when, about) = control_row_view(row);
    let translate = |text: &str| larp_core::i18n::translate(text).unwrap_or(text).to_owned();
    let values = (0..control_choice_count(row)).map(|i| translate(&control_choice_text(row, i))).collect();
    (translate(label), translate(&value), values, translate(about), vec![translate(when)], false, false)
}

fn nearest_idx(steps: &[f32], cur: f32) -> usize {
    steps
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (*a - cur).abs().total_cmp(&(*b - cur).abs()))
        .map_or(0, |(i, _)| i)
}

#[derive(Clone, Copy, Debug)]
struct Rebind {
    control_idx: usize,
    /// Wait for the Enter/A press that started rebinding to be released first.
    wait_release: bool,
}

#[derive(Default)]
pub(super) struct Menu {
    open: bool,
    page: usize,
    /// Per page: the option the cursor is on and the first one shown.
    cursor: [usize; PAGE_COUNT],
    top: [usize; PAGE_COUNT],
    /// While a value is being chosen: its index in the option's picks
    /// (0 the default on settings pages).
    edit: Option<usize>,
    /// While listening for a key or Mouse1..Mouse5 click to rebind.
    rebind: Option<Rebind>,
    /// Swallow keys until all keys are released after a rebind finishes.
    rebind_swallow: Option<Instant>,
    /// What was held at the last poll.
    held: u32,
    /// The direction repeating and when it repeats next.
    repeat: Option<(u32, Instant)>,
    /// Closed, and the title gets nothing until all is let go.
    swallow: Option<Instant>,
    /// A line for the next panel (status / feedback note).
    pub(super) note: Option<String>,
    values: Option<std::collections::BTreeMap<String, String>>,
    pub(super) look: super::look::Place,
    key_bindings_open: bool,
}

fn menu_path(s: &State) -> std::path::PathBuf { s.path.with_file_name("menu_style.ini") }
pub(super) fn value(s: &State, key: &str) -> Option<String> {
    if let Some(values) = &s.menu.values { return values.get(key).cloned(); }
    std::fs::read_to_string(menu_path(s)).unwrap_or_default().lines().filter_map(|line| {
        let line = line.split([';', '#']).next()?.trim();
        let (k, value) = line.split_once('=')?;
        (k.trim() == key).then(|| value.trim().to_owned())
    }).last()
}
pub(super) fn set_value(s: &mut State, key: &str, to: Option<&str>) {
    let mut values = s.menu.values.clone().unwrap_or_else(|| {
        std::fs::read_to_string(menu_path(s)).unwrap_or_default().lines().filter_map(|line| {
            let (key, value) = line.split([';', '#']).next()?.split_once('=')?;
            Some((key.trim().to_owned(), value.trim().to_owned()))
        }).collect()
    });
    match to { Some(to) => { values.insert(key.to_owned(), to.to_owned()); }, None => { values.remove(key); } }
    let text: String = values.iter().map(|(key, value)| format!("{key} = {value}\n")).collect();
    s.menu.values = Some(values);
    if let Err(error) = save(&menu_path(s), &text) { s.menu.note = Some(error.to_string()); }
}
pub(super) fn classic(s: &State) -> bool { value(s, "style").as_deref() != Some("new") }
pub(super) fn switch_style(s: &mut State) {
    let style = if classic(s) { "new" } else { "classic" };
    set_value(s, "style", Some(style));
    s.menu.edit = None;
    s.menu.look.choosing = None;
}
pub(super) const SEES: [u8; 9] = [0, 10, 20, 30, 40, 50, 60, 70, 80];
pub(super) fn see(s: &State) -> u8 { value(s, "see").and_then(|v| v.parse().ok()).filter(|v| SEES.contains(v)).unwrap_or(20) }
pub(super) fn open_key_bindings(s: &mut State) { s.menu.key_bindings_open = true; s.menu.page = CONTROLS_PAGE; s.menu.edit = None; }
pub(super) fn set_keyboard_driving(s: &mut State, on: bool) {
    if let Err(error) = mnk::set_keyboard_driving(on) { s.menu.note = Some(error.to_string()); }
}
pub(super) fn setting_label(setting: &larp_game::settings::Setting) -> &str {
    larp_core::i18n::lookup(&format!("setting.{}.label", setting.key))
        .or_else(|| larp_core::i18n::lookup(&format!("look.start.{}.label", setting.key))).unwrap_or(setting.label)
}
pub(super) fn setting_about(setting: &larp_game::settings::Setting) -> &str {
    if matches!(setting.target, Target::FrameGeneration | Target::FrameGenerator | Target::Reflex) && larp_gpu::xefg::requested() {
        return t("setting.xefg.about");
    }
    larp_core::i18n::lookup(&format!("setting.{}.about", setting.key))
        .or_else(|| larp_core::i18n::lookup(&format!("look.start.{}.about", setting.key))).unwrap_or(setting.about)
}
impl super::Opt {
    fn xefg_value(&self) -> Option<&'static str> {
        if !larp_gpu::xefg::requested() { return None; }
        match self.def.target { Target::FrameGenerator => Some("Intel XeFG"), Target::Reflex => Some("Intel XeLL"), _ => None }
    }
    fn forced_value(&self) -> Option<(&'static str, String)> {
        if let Some(value) = self.xefg_value() { return Some(("LARP_FG_BACKEND", value.into())); }
        if self.def.target == Target::FrameGeneration && larp_gpu::xefg::requested() { return Some(("LARP_FG_BACKEND", "2x".into())); }
        self.env.as_ref().map(|(text, _)| (self.def.env.unwrap_or("environment"), text.clone()))
    }
    fn menu_choices(&self) -> &'static [larp_game::settings::Choice] {
        let choices = self.def.choices;
        if self.def.target == Target::FrameGeneration && larp_gpu::xefg::requested() { return &choices[..choices.partition_point(|c| c.value <= 1.0)]; }
        choices
    }
    fn menu_pick(&self) -> Pick { self.wanted.map(|i| i.min(self.menu_choices().len() - 1)) }
}
pub fn menu_value(settings: &std::path::Path, key: &str) -> Option<String> {
    std::fs::read_to_string(settings.with_file_name("menu_style.ini")).ok()?.lines().filter_map(|line| {
        let (k, value) = line.split([';', '#']).next()?.split_once('=')?;
        (k.trim() == key).then(|| value.trim().to_owned())
    }).last()
}
pub fn chosen_console(settings: &std::path::Path) -> Option<bool> {
    match menu_value(settings, "console")?.as_str() { "series-s" => Some(true), "series-x" => Some(false), _ => None }
}
static CONSOLE_FIXED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn console_from_command_line(given: bool) { CONSOLE_FIXED.store(given, std::sync::atomic::Ordering::Relaxed); }
pub(super) fn console_fixed() -> bool { CONSOLE_FIXED.load(std::sync::atomic::Ordering::Relaxed) }
pub(super) fn series_s(s: &State) -> bool { chosen_console(&s.path).unwrap_or(crate::console::current() == crate::console::Console::SeriesS) }
pub(super) fn switch_console(s: &mut State) { let next = if series_s(s) { "series-x" } else { "series-s" }; set_value(s, "console", Some(next)); }

/// The options of settings page `page`, by index into the state's: not one given
/// at the launch alone.
fn on_page(s: &State, page: usize) -> Vec<usize> {
    let mut list: Vec<usize> = (0..s.opts.len())
        .filter(|&i| s.opts[i].def.page == PAGES[usize::from(page == 2)] && !s.opts[i].def.ini_only())
        .collect();
    if page == 0 { list.push(STYLE_ROW); }
    list
}
const STYLE_ROW: usize = usize::MAX;

pub(super) fn index(pick: Pick) -> usize {
    pick.map_or(0, |i| i + 1)
}

pub(super) fn pick(index: usize) -> Pick {
    index.checked_sub(1)
}

/// Hide Native when the active profile, output or backend cannot use it.
/// Recheck on confirmation too, in case the backend changed while editing.
pub(super) fn hidden(def: &larp_game::settings::Setting, index: usize) -> bool {
    matches!(def.target, Target::UpscalerScale)
        && pick(index).is_some_and(|i| def.choices[i].value == 1.0)
        && !larp_gpu::dlss::native_available()
}

/// The next choice from `from` by `step` (1 or `n - 1`) of `n`, past those
/// the menu leaves out.
pub(super) fn step_choice(def: &larp_game::settings::Setting, from: usize, step: usize, n: usize) -> usize {
    let mut at = from;
    for _ in 0..n {
        at = (at + step) % n;
        if !hidden(def, at) {
            break;
        }
    }
    at
}

/// The menu's share of a poll of the input (without raw keyboard keys).
pub fn input(held: u32, anything: bool) -> bool {
    input_with_keys(held, anything, &[])
}

/// The menu's share of a poll of the input: `held` actions, `anything` pressed,
/// and `raw_vks` (currently held keyboard virtual keys for live key rebinding).
/// Returns true if the title is to get no input from this poll.
pub fn input_with_keys(mut held: u32, anything: bool, raw_vks: &[u8]) -> bool {
    let mut guard = state();
    let Some(s) = guard.as_mut() else {
        return false;
    };
    if s.menu.open && s.menu.rebind.is_none() {
        for (key, action) in [(b'M', STYLE), (b'Q', PREV_PAGE), (b'E', NEXT_PAGE), (0x20, RESET), (b'F', RESET_ALL)] {
            if raw_vks.contains(&key) { held |= action; }
        }
    }

    // While listening for a rebind, capture the next keyboard key or Mouse1..Mouse5 click.
    if s.menu.open
        && let Some(mut rb) = s.menu.rebind
    {
        if rb.wait_release {
            mnk::set_capturing_rebind(false);
            let _ = mnk::take_rebind_mouse_vk();
            if (held & CONFIRM) == 0 && raw_vks.is_empty() {
                rb.wait_release = false;
                s.menu.rebind = Some(rb);
                mnk::set_capturing_rebind(true);
            }
            s.menu.held = held;
            return true;
        }
        let is_modifier = |vk: u8| matches!(vk, 0x10..=0x12 | 0xA0..=0xA5);
        let key_vk = mnk::take_rebind_mouse_vk()
            .or_else(|| raw_vks.iter().copied().find(|&vk| vk != 0 && !is_modifier(vk)))
            .or_else(|| raw_vks.iter().copied().find(|&vk| vk != 0));
        if let Some(vk) = key_vk {
            mnk::set_capturing_rebind(false);
            if vk == 0x79 /* VK_F10 */ {
                close(s);
                s.menu.held = held;
                return true;
            }
            s.menu.rebind = None;
            s.menu.rebind_swallow = Some(Instant::now() + SWALLOW_MAX);
            let meta = mnk::CONTROLS[rb.control_idx];
            if vk == 0x1B /* Esc */ {
                s.menu.note = Some("Rebind cancelled.".to_owned());
            } else if vk == 0x2E /* Delete */ {
                s.menu.note = Some(match mnk::set_binding(meta.key, None) {
                    Ok(path) => format!(
                        "Cleared {} (saved {}).",
                        meta.label,
                        path.file_name().and_then(|n| n.to_str()).unwrap_or("bindings.ini")
                    ),
                    Err(e) => format!("Cleared {}, could not save ({e}).", meta.label),
                });
            } else {
                let name = mnk::vk_name(vk);
                s.menu.note = Some(match mnk::set_binding(meta.key, Some(vk)) {
                    Ok(path) => format!(
                        "Bound {} -> {name} ({}).",
                        meta.label,
                        path.file_name().and_then(|n| n.to_str()).unwrap_or("bindings.ini")
                    ),
                    Err(e) => format!("Could not bind {} -> {name} ({e}).", meta.label),
                });
            }
            show(s);
        }
        s.menu.held = held;
        return true;
    }

    if s.menu.open && s.menu.rebind_swallow.is_some() {
        let _ = mnk::take_rebind_mouse_vk();
        swallow(&mut s.menu.rebind_swallow, !raw_vks.is_empty() || held != 0, Instant::now());
        s.menu.held = held;
        return true;
    }

    let pressed = held & !s.menu.held;
    s.menu.held = held;
    if pressed != 0 { s.menu.look.pad = raw_vks.is_empty(); }
    if s.menu.open && pressed & STYLE != 0 && s.menu.rebind.is_none() {
        switch_style(s);
        s.menu.key_bindings_open = false;
        show(s);
        return true;
    }
    if pressed & FIRST_PERSON != 0
        && let Some(o) = s.opts.iter().position(|o| o.def.target == Target::FirstPerson)
    {
        change(s, o, Some(usize::from(!crate::firstperson::on())));
        if s.menu.open {
            show(s);
        }
    }
    if pressed & TOGGLE != 0 {
        if s.menu.open {
            close(s);
        } else {
            s.menu.open = true;
            s.menu.swallow = None;
            show(s);
        }
        return true;
    }
    if !s.menu.open {
        return swallow(&mut s.menu.swallow, anything, Instant::now());
    }
    let now = Instant::now();
    let mut act = pressed;
    match s.menu.repeat {
        _ if pressed & DIRECTIONS != 0 => {
            let d = pressed & DIRECTIONS;
            s.menu.repeat = Some((d & d.wrapping_neg(), now + REPEAT_AFTER));
        }
        Some((d, _)) if held & d == 0 => s.menu.repeat = None,
        Some((d, at)) if now >= at => {
            act |= d;
            s.menu.repeat = Some((d, now + REPEAT_EVERY));
        }
        _ => {}
    }
    if act != 0 {
        act_on(s, act);
        if s.menu.open {
            show(s);
        }
    }
    true
}

pub(super) fn close(s: &mut State) {
    mnk::set_capturing_rebind(false);
    s.menu.open = false;
    s.menu.edit = None;
    s.menu.rebind = None;
    s.menu.rebind_swallow = None;
    s.menu.key_bindings_open = false;
    s.menu.look.choosing = None;
    s.menu.repeat = None;
    s.menu.note = None;
    s.menu.swallow = Some(Instant::now() + SWALLOW_MAX);
    overlay::hide();
}
fn swallow(deadline: &mut Option<Instant>, anything: bool, now: Instant) -> bool {
    if deadline.is_some_and(|at| anything && now < at) { return true; }
    *deadline = None;
    false
}
pub fn from_pad(pad: bool) { if let Some(s) = state().as_mut() { s.menu.look.pad = pad; } }

fn control_choice_count(row: ControlRow) -> usize {
    match row {
        ControlRow::AimSensitivity => AIM_SENS_STEPS.len(),
        ControlRow::StickSensitivity => STICK_SENS_STEPS.len(),
        ControlRow::InvertY
        | ControlRow::KeyboardDriving
        | ControlRow::NativeActions
        | ControlRow::WheelWeaponSwitch => 2,
        ControlRow::SprintMode => mnk::SprintMode::ALL.len(),
        ControlRow::VehicleAutoCenter => 3,
        ControlRow::PromptStyle => mnk::PromptMode::ALL.len(),
        ControlRow::Bind(_) | ControlRow::ResetDefaults => 0,
    }
}

fn control_current_idx(row: ControlRow) -> usize {
    match row {
        ControlRow::AimSensitivity => nearest_idx(AIM_SENS_STEPS, mnk::aim_sensitivity()),
        ControlRow::StickSensitivity => nearest_idx(STICK_SENS_STEPS, mnk::stick_sensitivity()),
        ControlRow::InvertY => usize::from(mnk::invert_y()),
        ControlRow::SprintMode => mnk::SprintMode::ALL
            .iter()
            .position(|&m| m == mnk::sprint_mode())
            .unwrap_or(0),
        ControlRow::KeyboardDriving => usize::from(mnk::keyboard_driving_setting()),
        ControlRow::VehicleAutoCenter => match mnk::vehicle_auto_center_mode() {
            AutoCenterMode::Off => 0,
            AutoCenterMode::Auto => 1,
            AutoCenterMode::On => 2,
        },
        ControlRow::NativeActions => usize::from(mnk::native_actions_enabled()),
        ControlRow::WheelWeaponSwitch => usize::from(mnk::wheel_weapon_switch_enabled()),
        ControlRow::PromptStyle => mnk::PromptMode::ALL
            .iter()
            .position(|&m| m == mnk::prompt_mode())
            .unwrap_or(0),
        ControlRow::Bind(_) | ControlRow::ResetDefaults => 0,
    }
}

fn control_choice_text(row: ControlRow, idx: usize) -> String {
    match row {
        ControlRow::AimSensitivity => {
            format!("{:.4}", AIM_SENS_STEPS[idx.min(AIM_SENS_STEPS.len() - 1)])
        }
        ControlRow::StickSensitivity => {
            format!("{:.3}", STICK_SENS_STEPS[idx.min(STICK_SENS_STEPS.len() - 1)])
        }
        ControlRow::InvertY
        | ControlRow::KeyboardDriving
        | ControlRow::NativeActions
        | ControlRow::WheelWeaponSwitch => {
            if idx != 0 { "on" } else { "off" }.to_owned()
        }
        ControlRow::SprintMode => mnk::SprintMode::ALL
            .get(idx)
            .copied()
            .unwrap_or_default()
            .as_str()
            .to_owned(),
        ControlRow::VehicleAutoCenter => match idx {
            0 => "off",
            1 => "auto (1.5s)",
            _ => "on",
        }
        .to_owned(),
        ControlRow::PromptStyle => mnk::PromptMode::ALL
            .get(idx)
            .copied()
            .unwrap_or_default()
            .as_str()
            .to_owned(),
        ControlRow::Bind(_) | ControlRow::ResetDefaults => String::new(),
    }
}

fn apply_control_choice(s: &mut State, row: ControlRow, idx: usize) {
    let file_label = |p: &std::path::Path| {
        p.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("bindings.ini")
            .to_owned()
    };
    let res = match row {
        ControlRow::AimSensitivity => {
            let v = AIM_SENS_STEPS[idx.min(AIM_SENS_STEPS.len() - 1)];
            mnk::set_aim_sensitivity(v).map(|p| format!("AimSensitivity -> {v:.4} ({})", file_label(&p)))
        }
        ControlRow::StickSensitivity => {
            let v = STICK_SENS_STEPS[idx.min(STICK_SENS_STEPS.len() - 1)];
            mnk::set_stick_sensitivity(v).map(|p| format!("Sensitivity -> {v:.3} ({})", file_label(&p)))
        }
        ControlRow::InvertY => {
            let on = idx != 0;
            mnk::set_invert_y(on).map(|p| {
                format!("InvertY -> {} ({})", if on { "on" } else { "off" }, file_label(&p))
            })
        }
        ControlRow::SprintMode => {
            let mode = mnk::SprintMode::ALL.get(idx).copied().unwrap_or_default();
            mnk::set_sprint_mode(mode)
                .map(|p| format!("SprintMode -> {} ({})", mode.as_str(), file_label(&p)))
        }
        ControlRow::KeyboardDriving => {
            let on = idx != 0;
            mnk::set_keyboard_driving(on).map(|p| {
                format!("KeyboardDriving -> {} ({})", if on { "on" } else { "off" }, file_label(&p))
            })
        }
        ControlRow::VehicleAutoCenter => {
            let mode = match idx {
                0 => AutoCenterMode::Off,
                1 => AutoCenterMode::Auto,
                _ => AutoCenterMode::On,
            };
            mnk::set_vehicle_auto_center_mode(mode)
                .map(|p| format!("VehicleAutoCenter -> {} ({})", mode.as_str(), file_label(&p)))
        }
        ControlRow::NativeActions => {
            let on = idx != 0;
            mnk::set_native_actions_enabled(on).map(|p| {
                format!("NativeActions -> {} ({})", if on { "on" } else { "off" }, file_label(&p))
            })
        }
        ControlRow::WheelWeaponSwitch => {
            let on = idx != 0;
            mnk::set_wheel_weapon_switch_enabled(on).map(|p| {
                format!(
                    "WheelWeaponSwitch -> {} ({})",
                    if on { "on" } else { "off" },
                    file_label(&p)
                )
            })
        }
        ControlRow::PromptStyle => {
            let mode = mnk::PromptMode::ALL.get(idx).copied().unwrap_or_default();
            mnk::set_prompt_mode(mode).map(|p| {
                format!("Prompts -> {} (next start, {})", mode.as_str(), file_label(&p))
            })
        }
        ControlRow::Bind(_) | ControlRow::ResetDefaults => return,
    };
    s.menu.note = Some(match res {
        Ok(msg) => msg,
        Err(e) => format!("Could not save bindings.ini ({e})."),
    });
}

fn act_on_controls(s: &mut State, act: u32) {
    let list = control_rows();
    let at = s.menu.cursor[CONTROLS_PAGE].min(list.len().saturating_sub(1));
    let Some(&row) = list.get(at) else { return };
    s.menu.note = None;

    if let Some(e) = s.menu.edit {
        let n = control_choice_count(row).max(1);
        if act & (UP | LEFT) != 0 {
            s.menu.edit = Some((e + n - 1) % n);
        } else if act & (DOWN | RIGHT) != 0 {
            s.menu.edit = Some((e + 1) % n);
        } else if act & CONFIRM != 0 {
            s.menu.edit = None;
            apply_control_choice(s, row, e);
        } else if act & BACK != 0 {
            s.menu.edit = None;
        }
        return;
    }

    if act & UP != 0 {
        s.menu.cursor[CONTROLS_PAGE] = (at + list.len() - 1) % list.len();
    } else if act & DOWN != 0 {
        s.menu.cursor[CONTROLS_PAGE] = (at + 1) % list.len();
    } else if !s.menu.key_bindings_open && act & (LEFT | PREV_PAGE) != 0 {
        s.menu.page = (s.menu.page + PAGE_COUNT - 1) % PAGE_COUNT;
    } else if !s.menu.key_bindings_open && act & (RIGHT | NEXT_PAGE) != 0 {
        s.menu.page = (s.menu.page + 1) % PAGE_COUNT;
    } else if act & CONFIRM != 0 {
        if !mnk::enabled() {
            s.menu.note = Some("Mouse & Keyboard inactive (check Enabled=1 or bindings.ini syntax).".to_owned());
            return;
        }
        match row {
            ControlRow::Bind(i) => {
                s.menu.rebind = Some(Rebind { control_idx: i, wait_release: true });
                return;
            }
            ControlRow::ResetDefaults => {
                s.menu.note = Some(match mnk::reset_defaults() {
                    Ok(p) => format!(
                        "Reset controls to defaults ({}).",
                        p.file_name().and_then(|n| n.to_str()).unwrap_or("bindings.ini")
                    ),
                    Err(e) => format!("Could not reset bindings.ini ({e})."),
                });
            }
            _ => s.menu.edit = Some(control_current_idx(row)),
        }
    } else if act & BACK != 0 {
        if s.menu.key_bindings_open {
            s.menu.key_bindings_open = false;
            s.menu.edit = None;
        } else { close(s); }
        return;
    }

    let page = s.menu.page;
    let at = s.menu.cursor[page];
    let top = &mut s.menu.top[page];
    if at < *top {
        *top = at;
    } else if at >= *top + VISIBLE {
        *top = at + 1 - VISIBLE;
    }
}

fn act_on(s: &mut State, act: u32) {
    if s.menu.key_bindings_open { act_on_controls(s, act); return; }
    if !classic(s) && !s.menu.key_bindings_open {
        super::look::act_on(s, act);
        return;
    }
    let page = s.menu.page;
    if page == CONTROLS_PAGE {
        act_on_controls(s, act);
        return;
    }
    let list = on_page(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let Some(&o) = list.get(at) else { return };
    s.menu.note = None;
    if o == STYLE_ROW && act & CONFIRM != 0 {
        switch_style(s);
        return;
    }
    if let Some(e) = s.menu.edit {
        let def = s.opts[o].def;
        let n = def.choices.len() + 1;
        if act & (UP | LEFT) != 0 {
            s.menu.edit = Some(step_choice(def, e, n - 1, n));
        } else if act & (DOWN | RIGHT) != 0 {
            s.menu.edit = Some(step_choice(def, e, 1, n));
        } else if act & CONFIRM != 0 {
            s.menu.edit = None;
            if !hidden(def, e) {
                change(s, o, pick(e));
            }
        } else if act & BACK != 0 {
            s.menu.edit = None;
        }
        return;
    }
    if act & UP != 0 {
        s.menu.cursor[page] = (at + list.len() - 1) % list.len();
    } else if act & DOWN != 0 {
        s.menu.cursor[page] = (at + 1) % list.len();
    } else if act & (LEFT | PREV_PAGE) != 0 {
        s.menu.page = (page + PAGE_COUNT - 1) % PAGE_COUNT;
    } else if act & (RIGHT | NEXT_PAGE) != 0 {
        s.menu.page = (page + 1) % PAGE_COUNT;
    } else if act & CONFIRM != 0 {
        match s.opts[o].forced_value() {
            Some((var, _)) => {
                s.menu.note = Some(format!(
                    "Fixed by {var} in the environment: not changed here."
                ))
            }
            None => {
                let opt = &s.opts[o];
                let current = index(opt.wanted);
                // A saved Native may have come from a different profile.
                // Open on the effective choice without overwriting the file.
                s.menu.edit = Some(if hidden(opt.def, current) {
                    index(opt.def.choices.iter().position(|c| c.text == "quality"))
                } else {
                    current
                });
            }
        }
    } else if act & BACK != 0 {
        close(s);
        return;
    }
    let page = s.menu.page;
    let at = s.menu.cursor[page];
    let top = &mut s.menu.top[page];
    if at < *top {
        *top = at;
    } else if at >= *top + VISIBLE {
        *top = at + 1 - VISIBLE;
    }
}

/// The file's value of option `o` becomes `to`: written to the file at
/// once, and given to the title at once or at the next start.
pub(super) fn change(s: &mut State, o: usize, to: Pick) {
    let opt = &mut s.opts[o];
    if opt.wanted == to {
        return;
    }
    let (was, def) = (opt.text(opt.wanted), opt.def);
    opt.wanted = to;
    let text = to.map_or("default", |i| def.choices[i].text);
    s.file.set(def.key, text, def.page);
    let saved = match save(&s.path, &s.file.text()) {
        Ok(()) => format!("written to {}", s.path.display()),
        Err(e) => format!("not written to {} ({e})", s.path.display()),
    };
    let opt = &mut s.opts[o];
    let when = match opt.when(s.live) {
        w @ (When::Now | When::Reset) if !def.target.in_block() => {
            opt.running = to;
            super::ours(def.target, to.map(|i| def.choices[i].value));
            if w == When::Now { "at once, by the layer" } else { "at the title's frame reset, which the layer asks for" }
                .to_owned()
        }
        w @ (When::Now | When::Reset) => {
            opt.queued = Some(to);
            QUEUED.store(true, std::sync::atomic::Ordering::Release);
            if w == When::Now { "at once" } else { "at once, by the title's frame reset" }.to_owned()
        }
        When::Start(why) => format!("at the next start ({why})"),
    };
    println!(
        "settings       menu: {} {} -> {}, {when}; {saved}",
        def.key,
        was,
        opt.text(to)
    );
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    let mut col = 0usize;
    let mut is_first_word = true;
    for word in text.split_whitespace() {
        let word_w = larp_core::i18n::display_width(word);
        let need_space = usize::from(!is_first_word && col > 0);
        if col > 0 && col + need_space + word_w <= width {
            let line = lines.last_mut().expect("one line at least");
            if need_space > 0 {
                line.push(' ');
                col += 1;
            }
            line.push_str(word);
            col += word_w;
        } else if word_w <= width {
            if col > 0 {
                lines.push(String::new());
            }
            let line = lines.last_mut().expect("one line at least");
            line.push_str(word);
            col = word_w;
        } else {
            // Long CJK run or unspaced token: break on char boundaries by display width.
            if col > 0 && need_space > 0 {
                let first_cw = word.chars().next().map_or(1, larp_core::i18n::char_width);
                if col + 1 + first_cw <= width {
                    lines.last_mut().expect("one line at least").push(' ');
                    col += 1;
                } else {
                    lines.push(String::new());
                    col = 0;
                }
            }
            for ch in word.chars() {
                let cw = larp_core::i18n::char_width(ch);
                if col > 0 && col + cw > width {
                    lines.push(String::new());
                    col = 0;
                }
                lines.last_mut().expect("one line at least").push(ch);
                col += cw;
            }
        }
        is_first_word = false;
    }
    lines
}

fn span(column: u16, text: impl Into<String>, tone: Tone) -> Span {
    let text = text.into();
    let text = larp_core::i18n::translate(&text).map_or_else(|| text.clone(), str::to_owned);
    Span { column, text, tone }
}

fn row(band: Band, spans: Vec<Span>) -> Row {
    Row { band, spans }
}

fn rule() -> Row {
    row(Band::Rule, Vec::new())
}

fn when_text(when: When) -> (&'static str, Tone) {
    match when {
        When::Now => (t("menu.when.now"), Tone::Now),
        When::Reset => (t("menu.when.reset"), Tone::Now),
        When::Start(_) => (t("menu.when.start"), Tone::Later),
    }
}

fn title_bar(page: usize) -> Row {
    let mut title = vec![span(1, larp_core::i18n::text("menu.title"), Tone::Heading)];
    let page_names = [
        larp_core::i18n::text("menu.page.picture"),
        t("controls.heading"),
        larp_core::i18n::text("menu.page.untested"),
    ];
    let tabs_width: u16 = page_names
        .iter()
        .map(|name| larp_core::i18n::display_width(name) as u16 + 4)
        .sum();
    let mut column = (COLUMNS - 2).saturating_sub(tabs_width);
    for (i, name) in page_names.iter().enumerate() {
        let tone = if i == page { Tone::Value } else { Tone::Dim };
        let text = if i == page {
            format!("[{name}]")
        } else {
            format!(" {name} ")
        };
        let width = larp_core::i18n::display_width(&text) as u16 + 2;
        title.push(span(column, text, tone));
        column += width;
    }
    row(Band::Title, title)
}

fn control_row_view(r: ControlRow) -> (&'static str, String, &'static str, &'static str) {
    match r {
        ControlRow::AimSensitivity => (
            "Aim sensitivity",
            format!("{:.4}", mnk::aim_sensitivity()),
            "now",
            "1:1 native mouse sensitivity (rad/count). Hotkeys: [ / ] adjust live.",
        ),
        ControlRow::StickSensitivity => (
            "Stick sensitivity",
            format!("{:.3}", mnk::stick_sensitivity()),
            "now",
            "Mouse-to-right-stick speed (used on weapon wheel and Alt RightStickMouse).",
        ),
        ControlRow::InvertY => (
            "Invert Y",
            if mnk::invert_y() { "on" } else { "off" }.to_owned(),
            "now",
            "Invert vertical 1:1 mouse aiming.",
        ),
        ControlRow::SprintMode => (
            "Sprint mode",
            mnk::sprint_mode().as_str().to_owned(),
            "now",
            "Optional Auto-Sprint mode: tap (auto-tap A), holda (hold A), click/hold (LS for Standard FPS).",
        ),
        ControlRow::KeyboardDriving => (
            "Keyboard driving",
            if mnk::keyboard_driving_setting() { "on" } else { "off" }.to_owned(),
            "now",
            "W/S gas/brake, Shift/Ctrl lean, Space handbrake (boats keep jump), Q/E aircraft yaw. F5 toggles.",
        ),
        ControlRow::VehicleAutoCenter => (
            "Vehicle auto-center",
            match mnk::vehicle_auto_center_mode() {
                AutoCenterMode::Off => "off",
                AutoCenterMode::Auto => "auto (1.5s)",
                AutoCenterMode::On => "on",
            }
            .to_owned(),
            if crate::vehicle::auto_center_hook_active() { "now" } else { "next start" },
            "Vehicle follow camera: auto (1.5s mouse hold), off (never), or on (stock). F8 cycles live.",
        ),
        ControlRow::NativeActions => (
            "Native PC actions",
            if mnk::native_actions_enabled() { "on" } else { "off" }.to_owned(),
            "now",
            larp_core::i18n::text("mnk.ui.native_about"),
        ),
        ControlRow::WheelWeaponSwitch => (
            "Wheel weapon switch",
            if mnk::wheel_weapon_switch_enabled() { "on" } else { "off" }.to_owned(),
            "now",
            "Scroll wheel cycles weapons on foot and items inside Weapon Wheel (Map zoom and Menus unaffected).",
        ),
        ControlRow::PromptStyle => (
            "Button prompts",
            mnk::prompt_mode().as_str().to_owned(),
            "next start",
            "On-screen icon style: auto (PC key caps with bindings.ini), keys, xbox, or playstation.",
        ),
        ControlRow::Bind(i) => {
            let m = mnk::CONTROLS[i];
            let legacy = mnk::legacy_profile().is_some();
            let old_key = match m.key {
                "A" => "sprint", "B" => "reload", "X" => "jump", "LS" => "crouch",
                "View" => "view", "Y" => "enter_vehicle", "RB" => "cover", _ => "",
            };
            let label_key = if legacy && !old_key.is_empty() {
                format!("controls.bind.{old_key}.label")
            } else { format!("mnk.control.{}.label", m.key.to_ascii_lowercase()) };
            let about_key = if legacy && !old_key.is_empty() {
                format!("controls.bind.{old_key}.about")
            } else { format!("mnk.control.{}.about", m.key.to_ascii_lowercase()) };
            (larp_core::i18n::lookup(&label_key).unwrap_or(m.label), mnk::format_binding(m.key),
                "rebind", larp_core::i18n::lookup(&about_key).unwrap_or(m.about))
        }
        ControlRow::ResetDefaults => (
            "Reset controls to defaults",
            "press Enter".to_owned(),
            "now",
            "Restore all default Mouse & Keyboard settings and bindings in bindings.ini.",
        ),
    }
}
fn control_row_info(item: ControlRow) -> (&'static str, String, &'static str, &'static str) {
    let (label, value, when, about) = control_row_view(item);
    let when = match when { "next start" => "menu.when.start", "rebind" => "controls.edit", _ => "menu.when.now" };
    (larp_core::i18n::translate(label).unwrap_or(label), larp_core::i18n::translate(&value).unwrap_or(&value).to_owned(), when,
        larp_core::i18n::translate(about).unwrap_or(about))
}
fn classic_value(opt: &super::Opt, pick: Pick) -> String {
    if pick.is_none() && matches!(opt.def.target, Target::Upscaler | Target::FrameGenerator) {
        return format!("{} ({})", t("menu.value.default"), t("menu.default.dlss_or_fsr"));
    }
    opt.display_text(pick)
}

fn controls_panel(s: &State) -> Panel {
    let list = control_rows();
    let at = s.menu.cursor[TAB_CONTROLS].min(list.len().saturating_sub(1));
    let top = s.menu.top[TAB_CONTROLS];
    let mut rows = Vec::new();
    rows.push(if s.menu.key_bindings_open {
        row(Band::Title, vec![span(1, t("controls.key_bindings"), Tone::Heading)])
    } else {
        title_bar(TAB_CONTROLS)
    });
    rows.push(row(
        Band::Plain,
        vec![
            span(1, t(if mnk::legacy_profile().is_some() { "mnk.ui.legacy_live" } else { "mnk.ui.live" }), Tone::Dim),
            span(WHEN_AT + 6, format!("{}/{}", at + 1, list.len()), Tone::Dim),
        ],
    ));
    rows.push(rule());
    let mut selected_long_binding = None;

    for slot in 0..VISIBLE {
        let Some(&item) = list.get(top + slot) else {
            rows.push(row(Band::Plain, Vec::new()));
            continue;
        };
        let selected = top + slot == at;
        let (label, value, tag, _) = control_row_info(item);
        let label_tone = if selected { Tone::Heading } else { Tone::Text };
        let mut spans = vec![span(LABEL_AT, label, label_tone)];
        let tag_tone = match tag {
            "menu.when.env" => Tone::Fixed,
            "menu.when.start" => Tone::Later,
            _ => Tone::Now,
        };
        if selected && s.menu.rebind.is_some() {
            spans.push(span(VALUE_AT, t("controls.press_key"), Tone::Later));
            spans.push(span(WHEN_AT, t("controls.listening"), Tone::Later));
        } else if selected && let Some(e) = s.menu.edit {
            spans.push(span(
                VALUE_AT,
                format!("< {} >", control_choice_text(item, e)),
                Tone::Value,
            ));
            spans.push(span(WHEN_AT, t(tag), tag_tone));
        } else {
            let width = larp_core::i18n::display_width(&value);
            let long_binding = matches!(item, ControlRow::Bind(_)) && width >= usize::from(WHEN_AT - VALUE_AT);
            let available = usize::from(COLUMNS - VALUE_AT - 1);
            let value = if long_binding && width > available {
                let preview = wrap(&value, available - 3).into_iter().next().unwrap_or_default();
                if selected {
                    selected_long_binding = Some(value);
                }
                format!("{preview}...")
            } else {
                value
            };
            spans.push(span(VALUE_AT, value, Tone::Value));
            if !long_binding {
                spans.push(span(WHEN_AT, t(tag), tag_tone));
            }
        }
        rows.push(row(
            if selected {
                Band::Selected
            } else {
                Band::Plain
            },
            spans,
        ));
    }

    rows.push(rule());
    if let Some(binding) = selected_long_binding {
        for line in wrap(&binding, usize::from(COLUMNS - 2)).into_iter().take(3) {
            rows.push(row(Band::Plain, vec![span(1, line, Tone::Value)]));
        }
    }
    let selected_about = list
        .get(at)
        .map(|&item| control_row_info(item).3)
        .unwrap_or("");
    let mut about = wrap(selected_about, (COLUMNS - 2) as usize);
    about.resize(ABOUT_ROWS, String::new());
    for line in about.into_iter().take(ABOUT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, Tone::Text)]));
    }

    let effect_text = if s.menu.rebind.is_some() {
        t("controls.hint.rebind").to_owned()
    } else if let Some(ControlRow::Bind(i)) = list.get(at).copied() {
        let default = mnk::CONTROLS[i].default_text;
        message("controls.effect.binding", &[&default])
    } else {
        let key = match list.get(at) {
            Some(ControlRow::VehicleAutoCenter) if !crate::vehicle::auto_center_hook_active() => "look.console.next",
            _ => "controls.effect.option",
        };
        t(key).replace("controls.ini", "bindings.ini")
    };
    let mut effect = wrap(&effect_text, (COLUMNS - 2) as usize);
    effect.resize(EFFECT_ROWS, String::new());
    for line in effect.into_iter().take(EFFECT_ROWS) {
        rows.push(row(
            Band::Plain,
            vec![span(
                1,
                line,
                if s.menu.rebind.is_some() {
                    Tone::Later
                } else {
                    Tone::Now
                },
            )],
        ));
    }

    let max_status = (COLUMNS - 2) as usize;
    let mut status = s
        .menu
        .note
        .clone()
        .unwrap_or_else(|| message("controls.file", &[&mnk::bindings_path().unwrap_or_else(|| std::path::PathBuf::from("bindings.ini")).display()]));
    if larp_core::i18n::display_width(&status) > max_status {
        let mut width = 3;
        let tail: String = status
            .chars()
            .rev()
            .take_while(|&c| {
                width += larp_core::i18n::char_width(c);
                width <= max_status
            })
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        status = format!("...{tail}");
    }
    rows.push(row(Band::Plain, vec![span(1, status, Tone::Later)]));
    rows.push(rule());
    let hints = if s.menu.rebind.is_some() {
        t("controls.hint.rebind")
    } else if s.menu.edit.is_some() {
        t("controls.hint.edit")
    } else if s.menu.key_bindings_open {
        t("controls.hint.back")
    } else {
        t("controls.hint.navigate")
    };
    for line in wrap(hints, (COLUMNS - 2) as usize) {
        rows.push(row(Band::Plain, vec![span(1, line, Tone::Dim)]));
    }
    Panel { columns: COLUMNS, rows }
}

fn classic_panel(s: &State) -> Panel {
    let page = s.menu.page;
    if page == TAB_CONTROLS {
        return controls_panel(s);
    }
    let list = on_page(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let top = s.menu.top[page];
    let mut rows = Vec::new();
    rows.push(title_bar(page));
    let about_page = match page {
        TAB_PICTURE => larp_core::i18n::text("menu.page_about.picture"),
        _ => larp_core::i18n::text("menu.page_about.untested"),
    };
    rows.push(row(
        Band::Plain,
        vec![
            span(1, about_page, Tone::Dim),
            span(WHEN_AT + 6, format!("{}/{}", at + 1, list.len()), Tone::Dim),
        ],
    ));
    rows.push(rule());
    for slot in 0..VISIBLE {
        let Some(&o) = list.get(top + slot) else {
            rows.push(row(Band::Plain, Vec::new()));
            continue;
        };
        let selected = top + slot == at;
        if o == STYLE_ROW {
            let tone = if selected { Tone::Heading } else { Tone::Text };
            rows.push(row(
                if selected { Band::Selected } else { Band::Plain },
                vec![
                    span(LABEL_AT, larp_core::i18n::text("look.menu_style.label"), tone),
                    span(VALUE_AT, larp_core::i18n::text("look.menu_style.classic"), Tone::Value),
                    span(WHEN_AT, larp_core::i18n::text("menu.when.now"), Tone::Now),
                ],
            ));
            continue;
        }
        let opt = &s.opts[o];
        let label_tone = if selected { Tone::Heading } else { Tone::Text };
        let mut spans = vec![span(LABEL_AT, setting_label(opt.def), label_tone)];
        match (opt.forced_value(), s.menu.edit.filter(|_| selected)) {
            (Some((_, text)), _) => {
                spans.push(span(VALUE_AT, text, Tone::Fixed));
                spans.push(span(
                    WHEN_AT,
                    larp_core::i18n::text("menu.when.env"),
                    Tone::Fixed,
                ));
            }
            (None, Some(e)) => {
                spans.push(span(
                    VALUE_AT,
                    format!("< {} >", classic_value(opt, pick(e))),
                    Tone::Value,
                ));
                let (w, t) = when_text(opt.when(s.live));
                spans.push(span(WHEN_AT, w, t));
            }
            (None, None) => {
                spans.push(span(VALUE_AT, classic_value(opt, opt.menu_pick()), Tone::Value));
                let (w, t) = when_text(opt.when(s.live));
                spans.push(span(WHEN_AT, w, t));
            }
        }
        // A value longer than its column: the when-column gives way to it.
        if spans.iter().any(|sp| sp.column == VALUE_AT && larp_core::i18n::display_width(&sp.text) as u16 >= WHEN_AT - VALUE_AT) {
            spans.retain(|sp| sp.column != WHEN_AT);
        }
        rows.push(row(
            if selected {
                Band::Selected
            } else {
                Band::Plain
            },
            spans,
        ));
    }
    rows.push(rule());
    let style_row = list.get(at) == Some(&STYLE_ROW);
    let selected = list.get(at).filter(|&&o| o != STYLE_ROW).map(|&o| &s.opts[o]);
    let mut about = match selected {
        Some(o) => wrap(setting_about(o.def), (COLUMNS - 2) as usize),
        None if style_row => wrap(larp_core::i18n::text("look.menu_style.about"), (COLUMNS - 2) as usize),
        None => Vec::new(),
    };
    about.resize(ABOUT_ROWS, String::new());
    for line in about.into_iter().take(ABOUT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, Tone::Text)]));
    }
    let (effect, effect_tone, state_line) = match selected {
        Some(o) => match o.forced_value() {
            Some((var, text)) => (
                larp_core::i18n::format("menu.effect.env", &[&var, &text]),
                Tone::Fixed,
                if o.xefg_value().is_some() || o.def.target == Target::UpscalerScale {
                    super::ours_status(o.def.target)
                } else {
                    String::new()
                },
            ),
            _ => {
                let when = o.when(s.live);
                let tone = if matches!(when, When::Now | When::Reset) {
                    Tone::Now
                } else {
                    Tone::Later
                };
                let running = if o.wanted != o.running && !matches!(when, When::Now | When::Reset) {
                    larp_core::i18n::format("menu.status.this_run", &[&classic_value(o, o.running)])
                } else {
                    super::ours_status(o.def.target)
                };
                (file::when_localized(when), tone, running)
            }
        },
        None => (String::new(), Tone::Dim, String::new()),
    };
    let mut effect = wrap(&effect, (COLUMNS - 2) as usize);
    effect.resize(EFFECT_ROWS, String::new());
    for line in effect.into_iter().take(EFFECT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, effect_tone)]));
    }
    let line = s.menu.note.clone().unwrap_or(state_line);
    rows.push(row(Band::Plain, vec![span(1, line, Tone::Later)]));
    if s.manager.is_none() && selected.is_some_and(|o| o.def.target.in_block()) {
        let last = rows.len() - 1;
        rows[last] = row(
            Band::Plain,
            vec![span(
                1,
                larp_core::i18n::text("menu.status.no_hooks"),
                Tone::Fixed,
            )],
        );
    }
    rows.push(rule());
    let hints = if s.menu.edit.is_some() {
        larp_core::i18n::text("menu.hints.edit")
    } else {
        larp_core::i18n::text("menu.hints.browse")
    };
    rows.push(row(Band::Plain, vec![span(1, hints, Tone::Dim)]));
    Panel { columns: COLUMNS, rows }
}

fn show_controls(s: &State) { overlay::show(controls_panel(s)); }
fn show_classic(s: &State) { overlay::show(classic_panel(s)); }
fn show(s: &State) {
    if s.menu.key_bindings_open { show_controls(s); return; }
    if !classic(s) && super::look::show(s) { return; }
    show_classic(s);
}
#[cfg(test)]
mod tests {
    use super::*;

    fn display_state(page: usize) -> State {
        State { path: std::path::PathBuf::from("unused-settings.ini"), file: file::File::parse(""),
            opts: larp_game::settings::SETTINGS.iter().map(|def| super::super::Opt {
                def, wanted: None, running: None, queued: None, title: None, env: None,
            }).collect(), menu: Menu { page, ..Menu::default() }, manager: None, live: false, applied: false }
    }

    #[test]
    fn classic_layout_keeps_original_grid_and_long_values_yield_the_tag() {
        let s = display_state(TAB_PICTURE);
        let panel = classic_panel(&s);
        assert_eq!(panel.columns, 76);
        assert_eq!(panel.rows.len(), 25);
        assert_eq!(panel.rows[0], title_bar(TAB_PICTURE));
        assert_eq!(panel.rows[3].band, Band::Selected);
        assert!(panel.rows[3].spans.iter().any(|span| span.column == 2 && span.tone == Tone::Heading));
        assert!(panel.rows[3].spans.iter().any(|span| span.column == 34));
        for row in panel.rows.iter().filter(|row| matches!(row.band, Band::Plain | Band::Selected)) {
            if row.spans.iter().any(|span| span.column == VALUE_AT && larp_core::i18n::display_width(&span.text) >= usize::from(WHEN_AT - VALUE_AT)) {
                assert!(row.spans.iter().all(|span| span.column != WHEN_AT));
            }
        }
    }

    #[test]
    fn binding_subpage_keeps_navigation_on_the_visible_controls() {
        let mut s = display_state(TAB_CONTROLS);
        s.menu.key_bindings_open = true;
        act_on(&mut s, NEXT_PAGE);
        assert_eq!(s.menu.page, TAB_CONTROLS);
        act_on(&mut s, RIGHT);
        assert_eq!(s.menu.page, TAB_CONTROLS);
        act_on(&mut s, DOWN);
        assert_eq!(s.menu.cursor[TAB_CONTROLS], 1);
        act_on(&mut s, BACK);
        assert!(!s.menu.key_bindings_open);
    }

    #[test]
    #[ignore = "writes original classic panel previews; run with LARP_CLASSIC_SHOT"]
    fn classic_picture() {
        let Some(path) = std::env::var_os("LARP_CLASSIC_SHOT") else { return };
        larp_core::i18n::initialize(Some("zh-CN"));
        let path = std::path::PathBuf::from(path);
        std::fs::create_dir_all(&path).unwrap();
        for (page, name) in [(TAB_PICTURE, "picture"), (TAB_CONTROLS, "controls")] {
            let s = display_state(page);
            let panel = classic_panel(&s);
            show_classic(&s);
            for (w, h) in [(1920, 1080), (1280, 720)] {
                let (w, h, px) = overlay::raster_menu_preview(&panel, w, h).expect("classic raster");
                assert!(overlay::preview_middle(w, h).is_some(), "the real middle panel was installed");
                std::fs::write(path.join(format!("F10-classic-{name}-{w}x{h}.rgba")), px.into_iter().flatten().collect::<Vec<u8>>()).unwrap();
            }
        }
        overlay::hide();
    }

    #[test]
    fn close_and_rebind_release_wait_is_bounded() {
        let now = Instant::now();
        let mut wait = Some(now + SWALLOW_MAX);
        assert!(swallow(&mut wait, true, now + Duration::from_millis(1500)));
        assert!(!swallow(&mut wait, true, now + SWALLOW_MAX));
        assert!(wait.is_none(), "a stuck input must let the title resume");
        let mut wait = Some(now + SWALLOW_MAX);
        assert!(!swallow(&mut wait, false, now));
        assert!(wait.is_none(), "release resumes immediately");
    }

    /// The screen effects' help texts carry their warnings: each is shown whole in the
    /// panel's rows for it, and each label fits before the value's column.
    #[test]
    fn the_screen_effects_help_fits_the_panel() {
        for key in ["depth_of_field", "vignette", "aim_vignette", "dark_edges", "heat_haze"] {
            let def = larp_game::settings::SETTINGS.iter().find(|s| s.key == key).expect(key);
            let about = wrap(def.about, (COLUMNS - 2) as usize);
            assert!(about.len() <= ABOUT_ROWS, "{key}: {about:?}");
            assert!(def.about.starts_with("Experimental"), "{key}");
            assert!(def.label.chars().count() < usize::from(VALUE_AT - LABEL_AT), "{key}");
        }
    }
}
