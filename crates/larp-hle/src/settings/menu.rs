//! The settings menu over the game: toggled with F10, driven by a pad's
//! d-pad or left stick, A and B and the shoulders, or by the keyboard's
//! arrows, Enter, Escape, Tab and the page keys (`crate::modules::gameinput`
//! gives the buttons held at each of its polls). While it is open, and
//! briefly after it closes, the title is given no pad or keyboard input.
//! Drawn by `larp_gpu::overlay`.

use std::time::{Duration, Instant};

use larp_core::i18n::{format as message, text as t};
use larp_game::settings::{Page, Target, When};
use larp_gpu::overlay::{self, Band, Panel, Row, Span, Tone};

use crate::modules::gameinput::mouse;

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
/// Not the menu's: F7 switches the `first_person` option, menu open or not.
pub const FIRST_PERSON: u32 = 0x200;
/// The row picked back to its default (X on a pad, Space).
pub const RESET: u32 = 0x400;
/// Every option of the tab back to its default, asked first (Y on a pad, F).
pub const RESET_ALL: u32 = 0x800;

/// Whether the last press came from a pad (the new look shows its buttons).
pub fn from_pad(pad: bool) {
    if let Some(s) = state().as_mut() {
        s.menu.look.pad = pad;
    }
}

const DIRECTIONS: u32 = UP | DOWN | LEFT | RIGHT;
/// A direction held repeats after this, then this often.
const REPEAT_AFTER: Duration = Duration::from_millis(350);
const REPEAT_EVERY: Duration = Duration::from_millis(90);
/// A slow View + Menu release can take about a second. A stuck input must
/// still let the player resume after a bounded wait.
const SWALLOW_MAX: Duration = Duration::from_secs(2);

/// Digital inputs held when the menu closes or a binding is captured.
struct Swallow {
    pad_buttons: u32,
    keys: Vec<u8>,
    deadline: Instant,
}

impl Swallow {
    fn new(pad_buttons: u32, keys: &[u8], now: Instant) -> Self {
        Self { pad_buttons, keys: keys.to_vec(), deadline: now + SWALLOW_MAX }
    }

    /// Keep blocking while a captured input is down, up to the deadline.
    fn blocking(swallow: &mut Option<Self>, pad_buttons: u32, keys: &[u8], now: Instant) -> bool {
        let Some(wait) = swallow else { return false };
        let still_held = wait.pad_buttons & pad_buttons != 0
            || wait.keys.iter().any(|key| keys.contains(key));
        if still_held {
            if now < wait.deadline {
                return true;
            }
            tracing::warn!("settings menu: input still held after a two-second release wait");
        }
        *swallow = None;
        false
    }
}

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

const PAGE_COUNT: usize = 3;
const TAB_PICTURE: usize = 0;
const TAB_CONTROLS: usize = 1;
const TAB_UNTESTED: usize = 2;

/// Look sensitivity multiplier presets offered in `F10 -> Controls`.
const SENS_STEPS: &[f32] = &[
    0.20, 0.35, 0.50, 0.75, 1.00, 1.25, 1.50, 2.00, 2.50, 3.00, 4.00, 5.00,
];

/// Rows of the `Controls` tab: MnK options, rebindable actions, and Reset.
#[derive(Clone, Copy, Debug)]
enum ControlRow {
    Profile,
    Enabled,
    Sensitivity,
    InvertY,
    WheelInvert,
    VehicleAutoCenter,
    KeyboardDriving,
    Bind(usize),
    ResetDefaults,
}

fn control_rows() -> Vec<ControlRow> {
    let mut rows = vec![
        ControlRow::Profile,
        ControlRow::Enabled,
        ControlRow::Sensitivity,
        ControlRow::InvertY,
        ControlRow::WheelInvert,
        ControlRow::VehicleAutoCenter,
        ControlRow::KeyboardDriving,
    ];
    for i in 0..mouse::CONTROLS.len() {
        rows.push(ControlRow::Bind(i));
    }
    rows.push(ControlRow::ResetDefaults);
    rows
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
    /// While waiting for the user to press a key to rebind.
    rebind: Option<Rebind>,
    /// The binding editor opened from the new-look Controls tab.
    key_bindings_open: bool,
    /// Ignore navigation input briefly after a rebind finishes.
    rebind_swallow: Option<Swallow>,
    /// What was held at the last poll.
    held: u32,
    /// Digital input snapshot from the poll while the menu was open.
    last_pad_buttons: u32,
    last_keys: Vec<u8>,
    /// The direction repeating and when it repeats next.
    repeat: Option<(u32, Instant)>,
    /// Closed, and the title gets nothing until the close inputs are released or the wait expires.
    swallow: Option<Swallow>,
    /// A line for the next panel (a confirmation or refused change).
    pub(super) note: Option<String>,
    /// The menu's own file (style, console, see-through and the start
    /// options), as key and value; `None` until read.
    values: Option<std::collections::BTreeMap<String, String>>,
    /// Where the cursor is in the new look.
    pub(super) look: super::look::Place,
}

/// The menu's own file as it stands: read once, then as changed.
fn values(s: &State) -> std::collections::BTreeMap<String, String> {
    s.menu.values.clone().unwrap_or_else(|| super::menu_values(&s.path))
}

/// A value of the menu's own file.
pub(super) fn value(s: &State, key: &str) -> Option<String> {
    match &s.menu.values {
        Some(v) => v.get(key).cloned(),
        None => super::menu_values(&s.path).remove(key),
    }
}

/// A value of the menu's own file set (`None`: taken out) and the file written.
pub(super) fn set_value(s: &mut State, key: &str, to: Option<&str>) {
    let mut v = values(s);
    match to {
        Some(to) => v.insert(key.to_owned(), to.to_owned()),
        None => v.remove(key),
    };
    let text: String = v.iter().map(|(k, x)| format!("{k} = {x}\n")).collect();
    s.menu.values = Some(v);
    if let Err(e) = save(&super::menu_path(&s.path), &text) {
        println!("settings       menu: menu file not written ({e})");
    }
}

/// Whether the classic panel is shown: it is unless the menu file asks for the new look.
pub(super) fn classic(s: &State) -> bool {
    value(s, "style").as_deref() != Some("new")
}

/// The console chosen for the next start (true: Series S).
pub(super) fn series_s(s: &State) -> bool {
    match value(s, "console").as_deref() {
        Some("series-s") => true,
        Some("series-x") => false,
        _ => crate::console::current() == crate::console::Console::SeriesS,
    }
}

/// Whether the command line fixed the console.
pub(super) fn console_fixed() -> bool {
    super::CONSOLE_FROM_COMMAND_LINE.load(std::sync::atomic::Ordering::Relaxed)
}

/// The see-through choices of the new look's background, in percent.
pub(super) const SEES: [u8; 9] = [0, 10, 20, 30, 40, 50, 60, 70, 80];
/// Darner's: a fifth of the game shows through.
pub(super) const SEE_DEFAULT: u8 = 20;

/// How much of the game shows through the new look, in percent.
pub(super) fn see(s: &State) -> u8 {
    value(s, "see").and_then(|v| v.parse().ok()).filter(|v| SEES.contains(v)).unwrap_or(SEE_DEFAULT)
}

/// The see-through set to `to` and kept in the menu's file.
pub(super) fn set_see(s: &mut State, to: u8) {
    set_value(s, "see", Some(&to.to_string()));
}

/// The other console for the next start.
pub(super) fn switch_console(s: &mut State) {
    let to = !series_s(s);
    set_value(s, "console", Some(if to { "series-s" } else { "series-x" }));
    println!("settings       menu: console at the next start -> {}", if to { "Series S" } else { "Series X" });
}

/// The other style, kept in its file.
pub(super) fn switch_style(s: &mut State) {
    let to = !classic(s);
    set_value(s, "style", Some(if to { "classic" } else { "new" }));
}

/// The options of a settings page (`TAB_PICTURE` or `TAB_UNTESTED`), by index.
fn on_page(s: &State, page: usize) -> Vec<usize> {
    let target = match page {
        TAB_PICTURE => Page::Picture,
        TAB_UNTESTED => Page::Untested,
        _ => return Vec::new(),
    };
    let mut list: Vec<usize> = (0..s.opts.len())
        .filter(|&i| s.opts[i].def.page == target)
        .collect();
    // The first page ends with the menu's style: the way to the new look.
    if page == TAB_PICTURE {
        list.push(STYLE_ROW);
    }
    list
}

/// The menu's style as a row of the classic panel (not one of the options).
const STYLE_ROW: usize = usize::MAX;

/// Where `pick` stands in an option's picks: the default first.
pub(super) fn index(pick: Pick) -> usize {
    pick.map_or(0, |i| i + 1)
}

pub(super) fn pick(index: usize) -> Pick {
    index.checked_sub(1)
}

/// Whether the menu is shown (the map's mouse stays out of the way while it is).
pub fn is_open() -> bool {
    super::menu_open()
}

fn nearest_sens_idx(sens: f32) -> usize {
    SENS_STEPS
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            ((*a - sens).abs())
                .partial_cmp(&((*b - sens).abs()))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map_or(4, |(i, _)| i)
}

/// One menu poll with the held actions, digital pad buttons and keyboard virtual keys.
/// Returns true if the title is to get no input from this poll.
pub fn input(held: u32, pad_buttons: u32, raw_vks: &[u8]) -> bool {
    let mut guard = state();
    let Some(s) = guard.as_mut() else {
        return false;
    };
    poll(s, held, pad_buttons, raw_vks, Instant::now())
}

fn poll(s: &mut State, held: u32, pad_buttons: u32, raw_vks: &[u8], now: Instant) -> bool {
    if s.menu.open {
        s.menu.last_pad_buttons = pad_buttons;
        s.menu.last_keys.clear();
        s.menu.last_keys.extend_from_slice(raw_vks);
    }
    // While listening for a keybind press, capture the next keyboard key.
    if s.menu.open
        && let Some(mut rb) = s.menu.rebind
    {
        if rb.wait_release {
            let _ = mouse::take_rebind_mouse_vk();
            if (held & CONFIRM) == 0 && raw_vks.is_empty() {
                rb.wait_release = false;
                s.menu.rebind = Some(rb);
            }
            s.menu.held = held;
            return true;
        }
        let pressed = held & !s.menu.held;
        s.menu.held = held;
        if let Some(vk) = rebind_key(pressed, raw_vks) {
            s.menu.rebind = None;
            mouse::set_capturing_rebind(false);
            s.menu.rebind_swallow = Some(Swallow::new(pad_buttons, raw_vks, now));
            let meta = mouse::CONTROLS[rb.control_idx];
            if vk == 0x1B {
                s.menu.note = Some(t("controls.rebind.cancelled").to_owned());
            } else if vk == 0x2E {
                match mouse::clear_control(meta.key) {
                    Ok(path) => {
                        let file = path.file_name().unwrap_or_default().to_string_lossy();
                        s.menu.note = Some(message("controls.rebind.cleared", &[&meta.label(), &file]));
                    }
                    Err(e) => {
                        s.menu.note = Some(message("controls.save_error", &[&e]));
                    }
                }
            } else {
                match mouse::rebind_control(meta.key, vk) {
                    Ok((name, path)) => {
                        println!(
                            "controls       rebound {} -> {} (written to {})",
                            meta.key,
                            name,
                            path.display()
                        );
                        let file = path.file_name().unwrap_or_default().to_string_lossy();
                        let label = mouse::format_binding(meta.key);
                        s.menu.note = Some(message("controls.rebind.bound", &[&meta.label(), &label, &file]));
                    }
                    Err(e) => {
                        s.menu.note = Some(message("controls.save_error", &[&e]));
                    }
                }
            }
            show(s);
        }
        return true;
    }

    if s.menu.open && s.menu.rebind_swallow.is_some() {
        Swallow::blocking(&mut s.menu.rebind_swallow, pad_buttons, raw_vks, now);
        // A key still down at timeout must not register as a new press.
        s.menu.held = held;
        return true;
    }

    let pressed = held & !s.menu.held;
    s.menu.held = held;
    if pressed & FIRST_PERSON != 0
        && let Some(o) = s.opts.iter().position(|o| o.def.target == Target::FirstPerson)
    {
        // Its choices are off, on.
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
            super::set_menu_open(true);
            s.menu.swallow = None;
            show(s);
        }
        return true;
    }
    if !s.menu.open {
        return Swallow::blocking(&mut s.menu.swallow, pad_buttons, raw_vks, now);
    }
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

fn rebind_key(pressed: u32, raw_vks: &[u8]) -> Option<u8> {
    // The menu's Back action covers both Esc and the gamepad's B button.
    if pressed & BACK != 0 {
        return Some(0x1B);
    }
    // Prefer a side/middle mouse click or a non-modifier while allowing a
    // standalone Shift, Ctrl, or Alt binding.
    let is_modifier = |vk: u8| matches!(vk, 0x10..=0x12 | 0xA0..=0xA5);
    mouse::take_rebind_mouse_vk()
        .or_else(|| raw_vks.iter().copied().find(|&vk| vk != 0x79 && !is_modifier(vk)))
        .or_else(|| raw_vks.iter().copied().find(|&vk| vk != 0x79))
}

pub(super) fn close(s: &mut State) {
    s.menu.open = false;
    s.menu.look.choosing = None;
    super::set_menu_open(false);
    s.menu.edit = None;
    s.menu.rebind = None;
    s.menu.key_bindings_open = false;
    s.menu.rebind_swallow = None;
    mouse::set_capturing_rebind(false);
    s.menu.repeat = None;
    s.menu.note = None;
    s.menu.swallow = Some(Swallow::new(s.menu.last_pad_buttons, &s.menu.last_keys, Instant::now()));
    overlay::hide();
}

pub(super) fn open_key_bindings(s: &mut State) {
    s.menu.key_bindings_open = true;
    keep_cursor_in_view(s);
}

fn keep_cursor_in_view(s: &mut State) {
    let page = if s.menu.key_bindings_open { TAB_CONTROLS } else { s.menu.page };
    let at = s.menu.cursor[page];
    let top = &mut s.menu.top[page];
    if at < *top {
        *top = at;
    } else if at >= *top + VISIBLE {
        *top = at + 1 - VISIBLE;
    }
}

fn act_on(s: &mut State, act: u32) {
    if s.menu.key_bindings_open {
        act_on_controls(s, act);
        return;
    }
    if !classic(s) {
        super::look::act_on(s, act);
        return;
    }
    let page = s.menu.page;
    if page == TAB_CONTROLS {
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
    if let Some(e) = s.menu.edit.filter(|_| o != STYLE_ROW) {
        let n = s.opts[o].menu_choices().len() + 1;
        if act & (UP | LEFT) != 0 {
            s.menu.edit = Some((e + n - 1) % n);
        } else if act & (DOWN | RIGHT) != 0 {
            s.menu.edit = Some((e + 1) % n);
        } else if act & CONFIRM != 0 {
            s.menu.edit = None;
            change(s, o, pick(e));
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
    } else if act & CONFIRM != 0 && o != STYLE_ROW {
        match s.opts[o].forced_value() {
            Some((var, _)) => {
                s.menu.note = Some(larp_core::i18n::format("menu.note.fixed_by_env", &[&var]));
            }
            None => s.menu.edit = Some(index(s.opts[o].menu_pick())),
        }
    } else if act & BACK != 0 {
        close(s);
        return;
    }
    keep_cursor_in_view(s);
}

fn control_choice_count(row: ControlRow) -> usize {
    match row {
        ControlRow::Enabled
        | ControlRow::InvertY
        | ControlRow::WheelInvert
        | ControlRow::KeyboardDriving
        | ControlRow::ResetDefaults => 2,
        ControlRow::VehicleAutoCenter => 3,
        ControlRow::Profile => mouse::Profile::ALL.len(),
        ControlRow::Sensitivity => SENS_STEPS.len(),
        ControlRow::Bind(_) => 0,
    }
}

fn control_current_edit_idx(row: ControlRow) -> usize {
    match row {
        ControlRow::Profile => mouse::Profile::ALL
            .iter()
            .position(|&p| p == mouse::profile())
            .unwrap_or(0),
        ControlRow::Enabled => usize::from(mouse::live_enabled()),
        ControlRow::Sensitivity => nearest_sens_idx(mouse::look_sensitivity()),
        ControlRow::InvertY => usize::from(mouse::look_invert_y()),
        ControlRow::WheelInvert => usize::from(mouse::wheel_invert()),
        ControlRow::VehicleAutoCenter => match mouse::vehicle_auto_center_mode() {
            mouse::AutoCenterMode::Off => 0,
            mouse::AutoCenterMode::Auto => 1,
            mouse::AutoCenterMode::On => 2,
        },
        ControlRow::KeyboardDriving => usize::from(mouse::keyboard_driving_wanted()),
        ControlRow::ResetDefaults => 0, // Cancel is selected on entry.
        ControlRow::Bind(_) => 0,
    }
}

fn control_edit_choice_text(row: ControlRow, idx: usize) -> String {
    match row {
        ControlRow::Profile => mouse::Profile::ALL[idx.min(mouse::Profile::ALL.len() - 1)]
            .label()
            .to_owned(),
        ControlRow::Enabled | ControlRow::InvertY | ControlRow::WheelInvert | ControlRow::KeyboardDriving => {
            control_on_off(idx != 0).to_owned()
        }
        ControlRow::VehicleAutoCenter => match idx {
            0 => t("menu.choice.off").to_owned(),
            1 => t("controls.auto_center.auto").to_owned(),
            _ => t("menu.choice.on").to_owned(),
        },
        ControlRow::Sensitivity => format!("{:.2}", SENS_STEPS[idx.min(SENS_STEPS.len() - 1)]),
        ControlRow::ResetDefaults => match idx {
            1 => t("controls.reset.confirm").to_owned(),
            _ => t("controls.cancel").to_owned(),
        },
        ControlRow::Bind(_) => String::new(),
    }
}

fn control_on_off(enabled: bool) -> &'static str {
    t(if enabled { "menu.choice.on" } else { "menu.choice.off" })
}

fn apply_control_edit(s: &mut State, row: ControlRow, idx: usize) {
    let res = match row {
        ControlRow::Profile => {
            let profile = mouse::Profile::ALL[idx.min(mouse::Profile::ALL.len() - 1)];
            // Confirming a named preset reapplies its bindings, even when it
            // was already selected. Custom never replaces any bindings.
            if profile == mouse::Profile::Custom && profile == mouse::profile() {
                return;
            }
            mouse::set_profile(profile)
        }
        ControlRow::Enabled => mouse::set_live_enabled(idx != 0),
        ControlRow::Sensitivity => mouse::set_sensitivity(SENS_STEPS[idx.min(SENS_STEPS.len() - 1)]),
        ControlRow::InvertY => mouse::set_invert_y(idx != 0),
        ControlRow::WheelInvert => mouse::set_wheel_invert(idx != 0),
        ControlRow::VehicleAutoCenter => mouse::set_vehicle_auto_center_mode(match idx {
            0 => mouse::AutoCenterMode::Off,
            1 => mouse::AutoCenterMode::Auto,
            _ => mouse::AutoCenterMode::On,
        }),
        ControlRow::KeyboardDriving => mouse::set_keyboard_driving(idx != 0),
        ControlRow::ResetDefaults => match idx {
            1 => mouse::reset_controls(),
            _ => return,
        },
        ControlRow::Bind(_) => return,
    };
    match res {
        Ok(path) => {
            let (label, _, _, _) = control_row_info(row);
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            let value = control_edit_choice_text(row, idx);
            let msg = if matches!(row, ControlRow::Profile) {
                let key = if mouse::profile() == mouse::Profile::Custom {
                    "controls.profile.saved_custom"
                } else {
                    "controls.profile.saved"
                };
                message(key, &[&value, &file])
            } else if matches!(row, ControlRow::KeyboardDriving) {
                message("controls.saved.keyboard_driving", &[&value, &file])
            } else if matches!(row, ControlRow::ResetDefaults) {
                message("controls.reset.saved", &[&file])
            } else {
                message("controls.saved", &[&label, &value, &file])
            };
            println!("controls       menu: {msg}");
            s.menu.note = Some(msg);
        }
        Err(e) => {
            s.menu.note = Some(message("controls.save_error", &[&e]));
        }
    }
}

/// Changes keyboard driving from either menu style. The hook reads this
/// preference at title startup, so the row is marked as restart-required.
pub(super) fn set_keyboard_driving(s: &mut State, on: bool) {
    apply_control_edit(s, ControlRow::KeyboardDriving, usize::from(on));
}

fn act_on_controls(s: &mut State, act: u32) {
    let rows = control_rows();
    let at = s.menu.cursor[TAB_CONTROLS].min(rows.len().saturating_sub(1));
    let Some(&cur) = rows.get(at) else { return };
    s.menu.note = None;

    if let Some(e) = s.menu.edit {
        let n = control_choice_count(cur);
        if act & (UP | LEFT) != 0 {
            s.menu.edit = Some((e + n - 1) % n);
        } else if act & (DOWN | RIGHT) != 0 {
            s.menu.edit = Some((e + 1) % n);
        } else if act & CONFIRM != 0 {
            s.menu.edit = None;
            apply_control_edit(s, cur, e);
        } else if act & BACK != 0 {
            s.menu.edit = None;
        }
        return;
    }

    if act & UP != 0 {
        s.menu.cursor[TAB_CONTROLS] = (at + rows.len() - 1) % rows.len();
    } else if act & DOWN != 0 {
        s.menu.cursor[TAB_CONTROLS] = (at + 1) % rows.len();
    } else if !s.menu.key_bindings_open && act & (LEFT | PREV_PAGE) != 0 {
        s.menu.page = (TAB_CONTROLS + PAGE_COUNT - 1) % PAGE_COUNT;
    } else if !s.menu.key_bindings_open && act & (RIGHT | NEXT_PAGE) != 0 {
        s.menu.page = (TAB_CONTROLS + 1) % PAGE_COUNT;
    } else if act & CONFIRM != 0 {
        match cur {
            ControlRow::Enabled if mouse::controls_mode() == mouse::ControlsMode::Pad => {
                s.menu.note = Some(t("controls.env_pad").to_owned());
            }
            ControlRow::Bind(control_idx) => {
                mouse::set_capturing_rebind(true);
                s.menu.rebind = Some(Rebind {
                    control_idx,
                    wait_release: true,
                });
                s.menu.note = Some(t("controls.hint.rebind").to_owned());
            }
            _ => {
                s.menu.edit = Some(control_current_edit_idx(cur));
            }
        }
    } else if act & BACK != 0 {
        if s.menu.key_bindings_open {
            s.menu.key_bindings_open = false;
        } else {
            close(s);
        }
        return;
    }
    keep_cursor_in_view(s);
}

/// The file's value of option `o` becomes `to`: written to the file at
/// once, and given to the title at once or at the next start.
pub(super) fn change(s: &mut State, o: usize, to: Pick) {
    let opt = &mut s.opts[o];
    if opt.forced_value().is_some() || opt.wanted == to {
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
            if w == When::Now {
                "at once, by the layer"
            } else {
                "at the title's frame reset, which the layer asks for"
            }
            .to_owned()
        }
        w @ (When::Now | When::Reset) => {
            opt.queued = Some(to);
            QUEUED.store(true, std::sync::atomic::Ordering::Release);
            if w == When::Now {
                "at once"
            } else {
                "at once, by the title's frame reset"
            }
            .to_owned()
        }
        When::Start(why) => format!("at the next start ({why})"),
    };
    println!(
        "settings       menu: {} {} -> {}, {when}; {saved}",
        def.key,
        was,
        opt.text(to)
    );
    if def.target == Target::Upscaler
        && s.live
        && let Some(taa) = s.opts.iter_mut().find(|opt| opt.def.key == "taa")
        && taa.wanted.is_none()
        && taa.running.is_none()
        && taa.env.is_none()
    {
        taa.queued = Some(None);
        QUEUED.store(true, std::sync::atomic::Ordering::Release);
    }
}

/// Words / characters of `text` in lines of at most `width` display columns.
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
    Span {
        column,
        text: text.into(),
        tone,
    }
}

fn row(band: Band, spans: Vec<Span>) -> Row {
    Row { band, spans }
}

fn rule() -> Row {
    row(Band::Rule, Vec::new())
}

fn when_text(when: When) -> (&'static str, Tone) {
    match when {
        When::Now => (larp_core::i18n::text("menu.when.now"), Tone::Now),
        When::Reset => (larp_core::i18n::text("menu.when.reset"), Tone::Now),
        When::Start(_) => (larp_core::i18n::text("menu.when.start"), Tone::Later),
    }
}

pub(super) fn setting_label(def: &larp_game::settings::Setting) -> &str {
    let key = format!("setting.{}.label", def.key);
    larp_core::i18n::lookup(&key).unwrap_or(def.label)
}

pub(super) fn setting_about(def: &larp_game::settings::Setting) -> &str {
    if matches!(def.target, Target::FrameGeneration | Target::FrameGenerator | Target::Reflex)
        && larp_gpu::xefg::requested()
    {
        return t("setting.xefg.about");
    }
    let key = format!("setting.{}.about", def.key);
    larp_core::i18n::lookup(&key).unwrap_or(def.about)
}

fn title_row(page: usize) -> Row {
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

fn control_row_info(item: ControlRow) -> (&'static str, String, &'static str, &'static str) {
    match item {
        ControlRow::Profile => (
            t("controls.profile.label"),
            mouse::profile().label().to_owned(),
            "controls.open",
            t("controls.profile.about"),
        ),
        ControlRow::Enabled => (
            t("controls.keyboard.label"),
            control_on_off(mouse::live_enabled()).to_owned(),
            if mouse::controls_mode() == mouse::ControlsMode::Pad {
                "menu.when.env"
            } else {
                "menu.when.now"
            },
            t("controls.keyboard.about"),
        ),
        ControlRow::Sensitivity => (
            t("controls.sensitivity.label"),
            format!("{:.2}", mouse::look_sensitivity()),
            "menu.when.now",
            t("controls.sensitivity.about"),
        ),
        ControlRow::InvertY => (
            t("controls.invert_y.label"),
            control_on_off(mouse::look_invert_y()).to_owned(),
            "menu.when.now",
            t("controls.invert_y.about"),
        ),
        ControlRow::WheelInvert => (
            t("controls.wheel_invert.label"),
            control_on_off(mouse::wheel_invert()).to_owned(),
            "menu.when.now",
            t("controls.wheel_invert.about"),
        ),
        ControlRow::VehicleAutoCenter => (
            t("controls.auto_center.label"),
            control_edit_choice_text(item, control_current_edit_idx(item)),
            if crate::vehicle::auto_center_hook_active() {
                "menu.when.now"
            } else {
                "menu.when.start"
            },
            t("controls.auto_center.about"),
        ),
        ControlRow::KeyboardDriving => (
            t("controls.keyboard_driving.label"),
            control_on_off(mouse::keyboard_driving_wanted()).to_owned(),
            if mouse::keyboard_driving_wanted() == crate::vehicle::keyboard_driving() {
                "menu.when.now"
            } else {
                "menu.when.start"
            },
            t("controls.about.keyboard_driving"),
        ),
        ControlRow::Bind(i) => {
            let m = mouse::CONTROLS[i];
            (m.label(), mouse::format_binding(m.key), "controls.edit", m.about())
        }
        ControlRow::ResetDefaults => (
            t("controls.reset.label"),
            t("controls.choose").to_owned(),
            "controls.open",
            t("controls.reset.about"),
        ),
    }
}

fn show_controls(s: &State) {
    let list = control_rows();
    let at = s.menu.cursor[TAB_CONTROLS].min(list.len().saturating_sub(1));
    let top = s.menu.top[TAB_CONTROLS];
    let mut rows = Vec::new();
    rows.push(if s.menu.key_bindings_open {
        row(Band::Title, vec![span(1, t("controls.key_bindings"), Tone::Heading)])
    } else {
        title_row(TAB_CONTROLS)
    });
    rows.push(row(
        Band::Plain,
        vec![
            span(1, t("controls.intro"), Tone::Dim),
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
                format!("< {} >", control_edit_choice_text(item, e)),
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
        let default = mouse::CONTROLS[i].default_binding_label();
        message("controls.effect.binding", &[&default])
    } else {
        let key = match list.get(at) {
            Some(ControlRow::KeyboardDriving) => "look.console.next",
            Some(ControlRow::VehicleAutoCenter) if !crate::vehicle::auto_center_hook_active() => "look.console.next",
            Some(ControlRow::Enabled) if mouse::controls_mode() == mouse::ControlsMode::Pad => "controls.env_pad",
            _ => "controls.effect.option",
        };
        t(key).to_owned()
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
        .unwrap_or_else(|| message("controls.file", &[&mouse::controls_path().display()]));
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
    overlay::show(Panel {
        columns: COLUMNS,
        rows,
    });
}

/// The menu as it stands, shown from the next present: the new look, or
/// the classic panel if it is chosen or the new look cannot be painted.
fn show(s: &State) {
    if s.menu.key_bindings_open {
        show_controls(s);
        return;
    }
    if !classic(s) && super::look::show(s) {
        return;
    }
    show_classic(s);
}

/// The classic panel for the menu as it stands.
fn show_classic(s: &State) {
    let page = s.menu.page;
    if page == TAB_CONTROLS {
        show_controls(s);
        return;
    }
    let list = on_page(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let top = s.menu.top[page];
    let mut rows = Vec::new();
    rows.push(title_row(page));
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
                    format!("< {} >", opt.display_text(pick(e))),
                    Tone::Value,
                ));
                let (w, t) = when_text(opt.when(s.live));
                spans.push(span(WHEN_AT, w, t));
            }
            (None, None) => {
                spans.push(span(VALUE_AT, opt.display_text(opt.menu_pick()), Tone::Value));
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
                o.xefg_value().map_or_else(String::new, |_| super::ours_status(o.def.target)),
            ),
            _ => {
                let when = o.when(s.live);
                let tone = if matches!(when, When::Now | When::Reset) {
                    Tone::Now
                } else {
                    Tone::Later
                };
                let running = if o.wanted != o.running && !matches!(when, When::Now | When::Reset) {
                    larp_core::i18n::format("menu.status.this_run", &[&o.display_text(o.running)])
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
    overlay::show(Panel {
        columns: COLUMNS,
        rows,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_for_menu(menu: Menu) -> State {
        State {
            path: std::path::PathBuf::new(),
            file: file::File::parse(""),
            opts: Vec::new(),
            menu,
            manager: None,
            live: false,
            applied: false,
        }
    }

    #[test]
    fn a_fixed_frame_generation_backend_shows_the_runtime_choice() {
        const EXPECTED: &str = "LARP_TEST_EXPECTED_FG_BACKEND";
        if let Ok(expected) = std::env::var(EXPECTED) {
            let saved = if expected == "ngx" { "streamline" } else { "ngx" };
            let state = state_for_menu(Menu {
                values: Some([("fg_backend".to_owned(), saved.to_owned())].into()),
                ..Menu::default()
            });
            let index = super::super::extra::start("fg_backend").unwrap();
            assert!(super::super::extra::fixed(index));
            let shown = super::super::extra::current(&state, index);
            assert_eq!(super::super::extra::STARTS[index].values[shown].0, expected);
            let intel = expected == "xefg";
            for (target, label, override_text) in [
                (Target::FrameGenerator, "Intel XeFG", "fsr"),
                (Target::Reflex, "Intel XeLL", "off"),
                (Target::FrameGeneration, "2x", "6x"),
            ] {
                let def = larp_game::settings::SETTINGS.iter().find(|s| s.target == target).unwrap();
                let opt = super::super::Opt {
                    def, wanted: Some(def.choices.len() - 1), running: None, queued: None, title: None,
                    env: Some((override_text.to_owned(), def.choices.last().unwrap().value)),
                };
                let source = if intel && target != Target::FrameGeneration { "LARP_FG_BACKEND" } else { def.env.unwrap() };
                assert_eq!(opt.forced_value(), Some((source, if intel { label } else { override_text })));
                if target == Target::FrameGeneration {
                    let last = if intel { "2x" } else { "6x" };
                    assert_eq!(opt.menu_choices().last().unwrap().text, last);
                    assert_eq!(opt.def.choices[opt.menu_pick().unwrap()].text, last);
                    assert_eq!(opt.wanted, Some(5));
                }
            }
            return;
        }

        // The backend is a startup setting. Give each choice its own process.
        for (value, expected) in [(" SL ", "streamline"), ("ngx", "ngx"), (" XeFG ", "xefg")] {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "settings::menu::tests::a_fixed_frame_generation_backend_shows_the_runtime_choice"])
                .env("LARP_FG_BACKEND", value)
                .env(EXPECTED, expected)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}");
        }
    }

    #[test]
    fn control_defaults_offer_one_reset_and_start_on_cancel() {
        let mut s = state_for_menu(Menu {
            open: true,
            page: TAB_CONTROLS,
            ..Menu::default()
        });

        act_on_controls(&mut s, UP);
        assert!(matches!(
            control_rows()[s.menu.cursor[TAB_CONTROLS]],
            ControlRow::ResetDefaults
        ));
        act_on_controls(&mut s, CONFIRM);
        assert_eq!(s.menu.edit, Some(0));
        act_on_controls(&mut s, RIGHT);
        assert_eq!(s.menu.edit, Some(1));
        act_on_controls(&mut s, RIGHT);
        assert_eq!(s.menu.edit, Some(0));
        act_on_controls(&mut s, CONFIRM);
        assert!(s.menu.edit.is_none());
        assert!(s.menu.note.is_none());
    }

    #[test]
    fn new_look_key_bindings_returns_to_the_same_selection() {
        let mut s = state_for_menu(Menu {
            open: true,
            page: TAB_UNTESTED,
            values: Some([("style".to_owned(), "new".to_owned())].into()),
            ..Menu::default()
        });

        act_on(&mut s, NEXT_PAGE);
        act_on(&mut s, RIGHT);
        assert!(!s.menu.key_bindings_open);
        act_on(&mut s, CONFIRM);
        assert!(s.menu.key_bindings_open);

        act_on(&mut s, NEXT_PAGE);
        act_on(&mut s, LEFT);
        assert_eq!(s.menu.page, TAB_UNTESTED);
        assert!(s.menu.key_bindings_open);

        act_on(&mut s, DOWN);
        act_on(&mut s, DOWN);
        assert_eq!(s.menu.cursor[TAB_CONTROLS], 2);
        act_on(&mut s, CONFIRM);
        assert!(s.menu.edit.is_some());

        act_on(&mut s, BACK);
        assert!(s.menu.edit.is_none());
        assert!(s.menu.key_bindings_open);
        act_on(&mut s, BACK);
        assert!(!s.menu.key_bindings_open);
        assert!(s.menu.open);
        assert!(!classic(&s));

        act_on(&mut s, CONFIRM);
        assert!(s.menu.key_bindings_open);
        assert_eq!(s.menu.cursor[TAB_CONTROLS], 2);
    }

    #[test]
    fn gamepad_back_cancels_a_rebind_even_when_a_keyboard_key_is_down() {
        assert_eq!(rebind_key(BACK, &[b'Q']), Some(0x1B));
        assert_eq!(rebind_key(0, &[b'Q']), Some(b'Q'));
    }

    #[test]
    fn f10_close_releases_input_on_button_release_or_timeout() {
        const MENU: u32 = 0x1;
        const VIEW: u32 = 0x2;

        let mut s = state_for_menu(Menu { open: true, ..Menu::default() });
        assert!(poll(&mut s, TOGGLE | RIGHT, VIEW | MENU, &[], Instant::now()));
        assert!(!s.menu.open);
        let deadline = s.menu.swallow.as_ref().unwrap().deadline;
        assert!(poll(&mut s, RIGHT, VIEW, &[], deadline - Duration::from_secs(1)));
        // A stick still held right and a new key must not delay release.
        assert!(!poll(&mut s, RIGHT, 0, &[b'W'], deadline - Duration::from_millis(100)));

        s.menu.open = true;
        let f10 = &[0x79];
        assert!(poll(&mut s, TOGGLE, 0, f10, Instant::now()));
        let deadline = s.menu.swallow.as_ref().unwrap().deadline;
        assert!(poll(&mut s, TOGGLE, 0, f10, deadline - Duration::from_millis(1)));
        assert!(!poll(&mut s, TOGGLE, 0, f10, deadline));
        assert!(!poll(&mut s, TOGGLE, 0, f10, deadline + Duration::from_millis(8)));
        assert!(!s.menu.open);
    }

    #[test]
    fn f10_rebind_wait_keeps_held_actions_from_firing_at_timeout() {
        let now = Instant::now();
        let mut s = state_for_menu(Menu {
            open: true,
            rebind_swallow: Some(Swallow::new(0, &[0x79], now)),
            held: TOGGLE,
            ..Menu::default()
        });
        assert!(poll(&mut s, TOGGLE, 0, &[0x79], now + SWALLOW_MAX));
        assert!(s.menu.rebind_swallow.is_none());
        assert!(poll(&mut s, TOGGLE, 0, &[0x79], now + SWALLOW_MAX + Duration::from_millis(8)));
        assert!(s.menu.open);
    }
}
