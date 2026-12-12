//! Mouse and keyboard as a pad, from `bindings.ini` (`LARP_MNK_BINDINGS`,
//! the file's path; unset or a file that does not read: off). Ported from
//! Darner's `mnk.rs` (v2026.12.04.01): keys and mouse buttons press the
//! pad's buttons, triggers and left stick as the file binds them; the
//! mouse's motion is the right stick (the cursor kept at the window's
//! centre and hidden while the game window has the focus); each wheel notch
//! is a short press of `WheelUp` or `WheelDown`.
//!
//! Keys are read from the keyboard state the poll already has, so the F10
//! menu, which takes the keys while open, takes these too; the mouse's look
//! rests while it is open.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

use super::menumouse::UiMode;
use super::{
    A, B, DOWN, KeyState, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, PadState, RIGHT, RIGHT_SHOULDER, RIGHT_STICK, UP,
    VIEW, X, Y,
};
use crate::native_actions::StickContext;
use crate::vehicle::{AutoCenterMode, Seat};

/// The settings menu (F10) takes the input: the mouse rests and the cursor
/// is left free. Set by the poll (`menu_input`).
pub(super) static MENU_OPEN: AtomicBool = AtomicBool::new(false);
/// `F5` toggles Force On-Foot Mode live (disables vehicle/aircraft overrides).
static FORCE_ON_FOOT_MODE: AtomicBool = AtomicBool::new(false);
/// `F6` toggles manual cursor unlock so the player can free the mouse anytime.
static USER_UNLOCKED: AtomicBool = AtomicBool::new(false);
/// True while `F10 -> Controls` is listening for the next key or Mouse1..Mouse5 click.
static REBIND_CAPTURING: AtomicBool = AtomicBool::new(false);
/// Captures a Mouse1..Mouse5 click (VK 1, 2, 4, 5, 6) during `REBIND_CAPTURING`.
static REBIND_MOUSE_VK: AtomicU8 = AtomicU8::new(0);
/// Monotonic revision incremented on every live edit to `bindings.ini`.
static CONFIG_REV: AtomicU64 = AtomicU64::new(1);

pub(crate) fn set_capturing_rebind(on: bool) {
    REBIND_CAPTURING.store(on, Release);
    REBIND_MOUSE_VK.store(0, Relaxed);
}

pub(crate) fn take_rebind_mouse_vk() -> Option<u8> {
    match REBIND_MOUSE_VK.swap(0, Acquire) {
        0 => None,
        vk => Some(vk),
    }
}

/// Whether `vk` names a mouse button (`Mouse1`..`Mouse5` are the virtual
/// keys 1, 2, 4, 5 and 6).
fn is_mouse_button(vk: u8) -> bool {
    matches!(vk, 1..=6)
}

/// The mouse buttons the window's message loop has seen down, a bit per
/// virtual key: a press the 8 ms poll races with is still seen, and a
/// release is the real button-up.
static LATCHED: AtomicU32 = AtomicU32::new(0);

fn latched(vk: u8) -> bool {
    LATCHED.load(Relaxed) & (1 << vk) != 0
}

/// Forgets every button: the focus is gone, so no button-up is coming.
pub(crate) fn forget_buttons() {
    LATCHED.store(0, Relaxed);
}

/// A mouse button's message: its virtual key and whether it went down.
fn button_message(message: u32, wparam: usize) -> Option<(u8, bool)> {
    Some(match message {
        wm::WM_LBUTTONDOWN => (1u8, true),
        wm::WM_LBUTTONUP => (1u8, false),
        wm::WM_RBUTTONDOWN => (2, true),
        wm::WM_RBUTTONUP => (2, false),
        wm::WM_MBUTTONDOWN => (4, true),
        wm::WM_MBUTTONUP => (4, false),
        // The high word of `wparam`: XBUTTON1 is Mouse4, XBUTTON2 Mouse5.
        wm::WM_XBUTTONDOWN | wm::WM_XBUTTONUP => {
            let which = ((wparam >> 16) & 0xffff) as u16;
            (if which == 2 { 6 } else { 5 }, message == wm::WM_XBUTTONDOWN)
        }
        _ => return None,
    })
}

/// A mouse message from the window's loop. Returns whether it was a button's.
pub(crate) fn note_button(message: u32, wparam: usize) -> bool {
    let Some((vk, held)) = button_message(message, wparam) else {
        return false;
    };
    if held && larp_gpu::pipeline::holding_input() {
        // The hold may end before the next poll sees this press.
        SWALLOWED.fetch_or(1 << vk, Relaxed);
    } else if held {
        LATCHED.fetch_or(1 << vk, Relaxed);
    } else {
        LATCHED.fetch_and(!(1 << vk), Relaxed);
        SWALLOWED.fetch_and(!(1 << vk), Relaxed);
    }
    true
}

const BUTTONS: &[(&str, u32)] = &[
    ("A", A),
    ("B", B),
    ("X", X),
    ("Y", Y),
    ("LB", LEFT_SHOULDER),
    ("RB", RIGHT_SHOULDER),
    ("LS", LEFT_STICK),
    ("RS", RIGHT_STICK),
    ("Menu", MENU),
    ("View", VIEW),
    ("DpadUp", UP),
    ("DpadDown", DOWN),
    ("DpadLeft", LEFT),
    ("DpadRight", RIGHT),
];
/// The triggers, the left stick's four ways and the right stick's (look,
/// beside the mouse).
const AXES: [&str; 10] =
    ["LT", "RT", "MoveLeft", "MoveRight", "MoveDown", "MoveUp", "LookLeft", "LookRight", "LookDown", "LookUp"];

/// The wheel as two pseudo virtual keys (0x0E and 0x0F are unassigned).
const WHEEL_UP: u8 = 0x0E;
const WHEEL_DOWN: u8 = 0x0F;
/// One notch, as `WM_MOUSEWHEEL` counts.
const WHEEL_DELTA: i32 = 120;
/// A notch presses its key this long, then lets go this long.
const WHEEL_PULSE_MS: u64 = 70;
const WHEEL_GAP_MS: u64 = 40;
/// Notches waiting, at most.
const WHEEL_QUEUE_MAX: usize = 16;

/// Wheel deltas as presses: each whole notch one short press, one after
/// another.
#[derive(Default)]
struct Wheel {
    /// Delta short of a whole notch.
    rest: i32,
    queue: VecDeque<u8>,
    /// The key being pressed, and until when (ms).
    now: Option<(u8, u64)>,
    /// No new press before this (ms).
    free_at: u64,
}

impl Wheel {
    /// A delta (positive: up); a turn the other way drops what was left.
    fn scroll(&mut self, delta: i32) {
        if delta != 0 && self.rest != 0 && (delta < 0) != (self.rest < 0) {
            self.rest = 0;
        }
        self.rest = self.rest.saturating_add(delta);
        let key = if self.rest > 0 { WHEEL_UP } else { WHEEL_DOWN };
        let n = (self.rest / WHEEL_DELTA).unsigned_abs() as usize;
        self.rest %= WHEEL_DELTA;
        for _ in 0..n {
            if self.queue.len() < WHEEL_QUEUE_MAX {
                self.queue.push_back(key);
            }
        }
    }

    /// The pseudo key pressed at `ms`, if any.
    fn poll(&mut self, ms: u64) -> Option<u8> {
        if let Some((key, until)) = self.now {
            if ms < until {
                return Some(key);
            }
            self.now = None;
            self.free_at = until + WHEEL_GAP_MS;
        }
        if ms >= self.free_at
            && let Some(key) = self.queue.pop_front()
        {
            self.now = Some((key, ms + WHEEL_PULSE_MS));
            return Some(key);
        }
        None
    }
}

fn wheel() -> MutexGuard<'static, Wheel> {
    static WHEEL: OnceLock<Mutex<Wheel>> = OnceLock::new();
    WHEEL.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// A `WM_MOUSEWHEEL` delta from the window procedure: counted while mouse
/// and keyboard is on, the window has the focus and F10 is closed.
pub(crate) fn wheel_scroll(hwnd: HWND, delta: i32) {
    if enabled() && !MENU_OPEN.load(Relaxed) && unsafe { wm::GetForegroundWindow() } == hwnd {
        let delta = if load_bindings().is_some_and(|b| b.legacy.wheel_invert) { delta.saturating_neg() } else { delta };
        wheel().scroll(delta);
        crate::native_actions::note_wheel(delta);
    }
}

/// True while mouse button `vk` (`1..=6`) is held in-world (combining `WM_*BUTTONDOWN`
/// latching with live `GetAsyncKeyState` while respecting `SWALLOWED`, a click
/// that brought the window to the front (`FOCUS_CLICK`) and UI focus).
pub(crate) fn mouse_button_held(vk: u8) -> bool {
    if !is_mouse_button(vk) || MENU_OPEN.load(Relaxed) || crate::mouselook::ui_mode() != UiMode::None {
        return false;
    }
    if larp_gpu::pipeline::holding_input() || ignored_buttons() & (1 << vk) != 0 {
        return false;
    }
    // SAFETY: plain Win32 query.
    latched(vk) || unsafe { GetAsyncKeyState(i32::from(vk)) } < 0
}

pub(crate) fn force_on_foot_mode() -> bool {
    FORCE_ON_FOOT_MODE.load(Relaxed)
}

pub(crate) fn user_unlocked() -> bool {
    USER_UNLOCKED.load(Relaxed)
}

pub(crate) fn menu_open() -> bool {
    MENU_OPEN.load(Relaxed)
}

/// The native look's settings (`crate::mouselook`): `NativeAim` (1, or 0
/// for the right stick only), `AimSensitivity` (radians per mouse count,
/// unset: 0.0015), `InvertY` (0 or 1) and `MenuMouse` (1, or 0 for the
/// pad's way on menus and the map).
#[derive(Clone, Copy, Debug)]
pub(crate) struct AimSettings {
    pub native: bool,
    pub sensitivity: Option<f32>,
    pub invert_y: bool,
    pub menus: bool,
}

impl Default for AimSettings {
    fn default() -> Self {
        Self { native: true, sensitivity: None, invert_y: false, menus: true }
    }
}

/// On-screen button prompt style (`Prompts` in `bindings.ini`, read at startup).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PromptMode {
    /// Keyboard key caps while `bindings.ini` is active, stock Xbox icons otherwise.
    #[default]
    Auto,
    /// Force PC keyboard & mouse key caps matching `bindings.ini`.
    Keys,
    /// Keep stock Xbox icons.
    Xbox,
    /// PlayStation DualSense / DualShock symbols.
    PlayStation,
}

impl PromptMode {
    pub(crate) const ALL: [Self; 4] = [Self::Auto, Self::Keys, Self::Xbox, Self::PlayStation];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Keys => "keys",
            Self::Xbox => "xbox",
            Self::PlayStation => "playstation",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Self::Auto,
            "keys" | "keycaps" | "keyboard" | "kb" => Self::Keys,
            "xbox" => Self::Xbox,
            "playstation" | "ps" | "dualsense" => Self::PlayStation,
            _ => return None,
        })
    }
}

/// Vehicle controls settings (`crate::vehicle`), from `bindings.ini`:
/// `KeyboardDriving` (default 1) and `VehicleAutoCenter` (`auto` / `off` / `on`, default `auto`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct VehicleSettings {
    pub keyboard_driving: bool,
    pub auto_center: AutoCenterMode,
}

impl Default for VehicleSettings {
    fn default() -> Self {
        Self { keyboard_driving: true, auto_center: AutoCenterMode::Auto }
    }
}

/// Surgical native RAGE action bridge settings (`crate::native_actions`), from `bindings.ini`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NativeActionSettings {
    pub enabled: bool,
    pub wheel_weapon_switch: bool,
    pub headlights: u8,
    pub quick_throw: u8,
    pub switch_shoulder: u8,
    pub dive: u8,
    pub vehicle_aim: u8,
}

impl Default for NativeActionSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            wheel_weapon_switch: true,
            headlights: b'H',
            quick_throw: b'G',
            switch_shoulder: b'X',
            dive: 0x11, // Ctrl
            vehicle_aim: 2, // Mouse2
        }
    }
}

/// Metadata for each live-rebindable control shown in `F10 -> Controls`.
#[derive(Clone, Copy)]
pub(crate) struct ControlMeta {
    pub key: &'static str,
    pub aliases: &'static [&'static str],
    pub label: &'static str,
    pub about: &'static str,
    pub default_text: &'static str,
}

pub(crate) const CONTROLS: &[ControlMeta] = &[
    ControlMeta { key: "MoveUp", aliases: &[], label: "Move / Gas (LS Up)", about: "Move forward on foot, accelerate in vehicles when KeyboardDriving=1.", default_text: "W" },
    ControlMeta { key: "MoveDown", aliases: &[], label: "Back / Brake (LS Down)", about: "Move backward on foot, brake/reverse in vehicles when KeyboardDriving=1.", default_text: "S" },
    ControlMeta { key: "MoveLeft", aliases: &[], label: "Strafe / Steer Left", about: "Left stick left.", default_text: "A" },
    ControlMeta { key: "MoveRight", aliases: &[], label: "Strafe / Steer Right", about: "Left stick right.", default_text: "D" },
    ControlMeta { key: "Sprint", aliases: &[], label: "Auto-Sprint (Optional)", about: "Optional automatic sprint while moving. Modern PC uses Shift for left-stick sprint and Space for Xbox A.", default_text: "none" },
    ControlMeta { key: "RT", aliases: &[], label: "Shoot / Right Trigger", about: "Right trigger (shoot on foot, throttle up in aircraft).", default_text: "Mouse1, X" },
    ControlMeta { key: "LT", aliases: &[], label: "Aim / Left Trigger", about: "Left trigger (aim on foot, throttle down in aircraft).", default_text: "Mouse2, Z" },
    ControlMeta { key: "A", aliases: &[], label: "Jump / Confirm (A)", about: "Modern PC: Space jumps or climbs; Enter confirms. Both send Xbox A.", default_text: "Space, Enter" },
    ControlMeta { key: "B", aliases: &[], label: "Crouch / Cancel (B)", about: "Modern PC: Ctrl crouches; Backspace returns. Both send Xbox B.", default_text: "Ctrl, Backspace" },
    ControlMeta { key: "X", aliases: &[], label: "Reload / Camera (X)", about: "Modern PC: R sends Xbox X for melee/reload. V also sends D-Pad Down to cycle camera.", default_text: "R, V" },
    ControlMeta { key: "Y", aliases: &[], label: "Enter / Interact (Y)", about: "Modern PC: F or E interacts and enters/exits vehicles. Both send Xbox Y.", default_text: "F, E" },
    ControlMeta { key: "LB", aliases: &[], label: "Weapon Wheel / Loadout (LB)", about: "Xbox Left Bumper.", default_text: "Tab, Mouse4" },
    ControlMeta { key: "RB", aliases: &[], label: "Cover / Car Fire (RB)", about: "Xbox Right Bumper.", default_text: "Q, Mouse5" },
    ControlMeta { key: "LS", aliases: &[], label: "Sprint / Horn (LS)", about: "Modern PC: Shift sends Xbox left-stick click for sprint. The same pad button is the vehicle horn.", default_text: "Shift" },
    ControlMeta { key: "RS", aliases: &[], label: "Look Behind (RS)", about: "Xbox Right Stick click.", default_text: "C, Mouse3" },
    ControlMeta { key: "Focus", aliases: &[], label: "Focus / Special (LS+RS)", about: "1-button LS + RS press simultaneously.", default_text: "CapsLock" },
    ControlMeta { key: "Menu", aliases: &[], label: "Pause / Menu (Start)", about: "Open pause menu.", default_text: "Esc, P" },
    ControlMeta { key: "View", aliases: &[], label: "Map (View)", about: "Modern PC: M opens the map with Xbox View.", default_text: "M" },
    ControlMeta { key: "DpadUp", aliases: &[], label: "D-Pad Up (Phone)", about: "D-Pad Up / Cellphone.", default_text: "Up, 1" },
    ControlMeta { key: "DpadDown", aliases: &[], label: "D-Pad Down", about: "D-Pad Down / Quick Navigation.", default_text: "Down, V, 2" },
    ControlMeta { key: "DpadLeft", aliases: &[], label: "D-Pad Left", about: "D-Pad Left / Vehicle Menu.", default_text: "Left, 3" },
    ControlMeta { key: "DpadRight", aliases: &[], label: "D-Pad Right / Interact", about: "D-Pad Right / Context Interact / Partner Menu.", default_text: "Right, 4" },
    ControlMeta { key: "Handbrake", aliases: &[], label: "Driving Handbrake (A)", about: "Land-vehicle handbrake when KeyboardDriving=1 (boats keep Space=X to jump).", default_text: "Space" },
    ControlMeta { key: "VehicleDuck", aliases: &["vehicle_duck"], label: "Vehicle Duck / Headlights (B)", about: "While driving, hold to duck and tap to toggle headlights (Xbox B). Overrides this key's on-foot action and handbrake. Imported profiles retain their original headlights key.", default_text: "none" },
    ControlMeta { key: "AircraftYawLeft", aliases: &["aircraft_yaw_left", "YawLeft"], label: "Aircraft Yaw Left (X)", about: "Modern PC flight: A yaws left; Space fires. Explicit saved aircraft bindings remain in control.", default_text: "A" },
    ControlMeta { key: "AircraftYawRight", aliases: &["aircraft_yaw_right", "YawRight"], label: "Aircraft Yaw Right (B)", about: "Modern PC flight: D yaws right. Explicit saved aircraft bindings remain in control.", default_text: "D" },
    ControlMeta { key: "Headlights", aliases: &["headlights"], label: "Vehicle Headlights (Native)", about: "Optional native headlights without ducking. A VehicleDuck binding on the same key takes precedence.", default_text: "none" },
    ControlMeta { key: "QuickThrow", aliases: &["quick_throw"], label: "Quick Throw / Detonate", about: "Native PC quick-throw while aiming and detonate explosives (requires NativeActions=1).", default_text: "none" },
    ControlMeta { key: "SwitchShoulder", aliases: &["switch_shoulder"], label: "Switch Shoulder (Aiming)", about: "Native PC camera shoulder swap while aiming on foot without jumping (requires NativeActions=1).", default_text: "none" },
    ControlMeta { key: "Dive", aliases: &["dive"], label: "Swim Dive (Native)", about: "Native PC underwater dive key while swimming (requires NativeActions=1).", default_text: "none" },
    ControlMeta { key: "VehicleAim", aliases: &["vehicle_aim"], label: "Vehicle Drive-By Aim", about: "Native PC car/boat drive-by aim without braking or opening Weapon Wheel (requires NativeActions=1).", default_text: "Mouse2" },
    ControlMeta { key: "RightStickMouse", aliases: &["right_stick_mouse"], label: "Mouse -> Right Stick", about: "Hold under NativeAim=1 for a steady 360-degree Right Stick with mouse (hotwiring/lockpicking/fishing).", default_text: "Alt" },
    ControlMeta { key: "LookUp", aliases: &[], label: "Right Stick Up (Minigame)", about: "Keyboard Right Stick up fallback (hotwiring/lockpicking; yields W/S back to Left Stick in vehicles).", default_text: "I" },
    ControlMeta { key: "LookDown", aliases: &[], label: "Right Stick Down (Minigame)", about: "Keyboard Right Stick down fallback (hotwiring/lockpicking).", default_text: "K" },
    ControlMeta { key: "LookLeft", aliases: &[], label: "Right Stick Left (Minigame)", about: "Keyboard Right Stick left fallback (hotwiring/lockpicking).", default_text: "J" },
    ControlMeta { key: "LookRight", aliases: &[], label: "Right Stick Right (Minigame)", about: "Keyboard Right Stick right fallback (hotwiring/lockpicking).", default_text: "L" },
];

// Native look's default when a live edit removes AimSensitivity.
const DEFAULT_AIM_SENSITIVITY: f32 = 0.0015;

const DEFAULT_BINDINGS_INI: &str = "\
# Save to reload bindings while playing, or use F10 -> Controls.
# Restart the game to change Enabled, NativeAim, MenuMouse or prompt icons.
# Live hotkeys: F5 = on-foot mode, F6 = cursor lock, F8 = auto-center, [/] = AimSensitivity
Sensitivity = 0.135
NativeAim = 1
AimSensitivity = 0.0015
InvertY = 0
MenuMouse = 1
Prompts = auto
KeyboardDriving = 1
VehicleAutoCenter = auto
NativeActions = 1
WheelWeaponSwitch = 1
Headlights = none
QuickThrow = none
SwitchShoulder = none
Dive = none
VehicleAim = Mouse2
Handbrake = Space
VehicleDuck = none
AircraftYawLeft = Q
AircraftYawRight = E
Focus = CapsLock
RightStickMouse = Alt
MoveUp = W
MoveDown = S
MoveLeft = A
MoveRight = D
Sprint = none
SprintMode = tap
RT = Mouse1, X
LT = Mouse2, Z
A = Space, Enter
B = Ctrl, Backspace
X = R, V
Y = F, E
LB = Tab, Mouse4
RB = Q, Mouse5
LS = Shift
RS = C, Mouse3
Menu = Esc, P
View = M
DpadUp = Up, 1
DpadDown = Down, V, 2
DpadLeft = Left, 3
DpadRight = Right, 4
LookUp = I
LookDown = K
LookLeft = J
LookRight = L
";

/// The native look's settings; `None` while mouse and keyboard is off.
pub(crate) fn aim_settings() -> Option<AimSettings> {
    load_bindings().map(|b| b.aim)
}

/// Vehicle driving and camera auto-center settings; `None` while mouse and keyboard is off.
pub(crate) fn vehicle_settings() -> Option<VehicleSettings> {
    load_bindings().map(|b| b.vehicle)
}

/// Surgical native-action bridge settings; `None` while mouse and keyboard is off.
pub(crate) fn native_action_settings() -> Option<NativeActionSettings> {
    load_bindings().map(|b| effective_native_action_settings(&b))
}

fn effective_native_action_settings(b: &Bindings) -> NativeActionSettings {
    let mut settings = b.native_actions;
    // B already supplies the old lamp/duck action. Feeding the native lamp
    // mapping on the same key would toggle the light a second time.
    if b.vehicle_duck.contains(&settings.headlights) {
        settings.headlights = 0;
    }
    settings
}

fn flag(input: &str) -> Option<bool> {
    match input.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

fn is_unbound(input: &str) -> bool {
    matches!(input.trim().to_ascii_lowercase().as_str(), "" | "none" | "unbound" | "off")
}

struct Bindings {
    enabled: bool,
    buttons: Vec<(u8, u32)>,
    axes: [Vec<u8>; 10],
    sensitivity: f32,
    /// Keys that sprint: the left stick clicked as the player starts moving with one held.
    sprint: Vec<u8>,
    sprint_mode: SprintMode,
    aim: AimSettings,
    vehicle: VehicleSettings,
    native_actions: NativeActionSettings,
    prompts: PromptMode,
    /// 1-button Focus / Special (`LS + RS` simultaneously; default CapsLock).
    focus: Vec<u8>,
    /// Land-vehicle handbrake key (`Seat::Driver` -> `A`; default Space; yields to `X`
    /// on boats for boat-to-boat jump and in Cinematic Camera for Auto Drive).
    handbrake: u8,
    /// The original pad B vehicle action: tap lamps, hold to duck.
    /// Separate from the PC-only Headlights action, which has no duck hold.
    vehicle_duck: Vec<u8>,
    /// Aircraft yaw left / right keys (`Seat::AircraftPilot` -> `X` / `B`; default Q / E).
    aircraft_yaw_left: u8,
    aircraft_yaw_right: u8,
    /// Modifier held under `NativeAim = 1` to steer the analog Right Stick with the mouse
    /// (carjacking / lockpicking / fishing; default Alt).
    right_stick_mouse: u8,
    /// Extra portable-launcher controls, opt-in on imported profiles only.
    /// Native bindings keep their existing driving, aircraft and mouse model.
    legacy: LegacyControls,
}

#[derive(Default)]
struct LegacyControls {
    profile: Option<String>,
    wheel_invert: bool,
    walk: Vec<u8>,
    walk_scale: Option<f32>,
    ads_sensitivity: Option<f32>,
    left_stick_drag: Vec<u8>,
    right_stick_drag: Vec<u8>,
    stick_drag_range: Option<f32>,
    flight: [Option<Vec<u8>>; 8],
    flight_mouse: bool,
    horn: Vec<u8>,
    radio_wheel: Vec<u8>,
    lmb_melee: bool,
}

const LEGACY_FLIGHT: [&str; 8] = [
    "flight_throttle_up",
    "flight_throttle_down",
    "flight_pitch_down",
    "flight_pitch_up",
    "flight_roll_left",
    "flight_roll_right",
    "flight_fire",
    "flight_gear",
];

fn key_list(input: &str) -> Option<Vec<u8>> {
    if is_unbound(input) {
        Some(Vec::new())
    } else {
        input.split(',').map(key).collect()
    }
}

fn key(name: &str) -> Option<u8> {
    let name = name.trim().to_ascii_uppercase();
    if name.len() == 1 && name.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(name.as_bytes()[0]);
    }
    if let Some(hex) = name.strip_prefix("0X") {
        return u8::from_str_radix(hex, 16).ok().filter(|v| *v > 0 && *v < 255);
    }
    Some(match name.as_str() {
        "MOUSE1" | "LMB" | "LEFTMOUSE" => 1,
        "MOUSE2" | "RMB" | "RIGHTMOUSE" => 2,
        "MOUSE3" | "MMB" => 4,
        "MOUSE4" | "XBUTTON1" => 5,
        "MOUSE5" | "XBUTTON2" => 6,
        "WHEELUP" => WHEEL_UP,
        "WHEELDOWN" => WHEEL_DOWN,
        "BACKSPACE" | "BACK" => 8,
        "TAB" => 9,
        "ENTER" | "RETURN" => 13,
        "SHIFT" => 16,
        "LSHIFT" | "LEFT_SHIFT" | "LEFTSHIFT" => 0xA0,
        "RSHIFT" | "RIGHT_SHIFT" | "RIGHTSHIFT" => 0xA1,
        "CTRL" | "CONTROL" => 17,
        "LCTRL" | "LCONTROL" | "LEFT_CTRL" | "LEFTCTRL" => 0xA2,
        "RCTRL" | "RCONTROL" | "RIGHT_CTRL" | "RIGHTCTRL" => 0xA3,
        "ALT" | "MENU" => 18,
        "LALT" | "LMENU" | "LEFT_ALT" | "LEFTALT" => 0xA4,
        "RALT" | "RMENU" | "RIGHT_ALT" | "RIGHTALT" => 0xA5,
        "CAPSLOCK" | "CAPS" => 0x14,
        "ESC" | "ESCAPE" => 27,
        "SPACE" | "SPACEBAR" => 32,
        "PAGEUP" | "PGUP" => 0x21,
        "PAGEDOWN" | "PGDN" => 0x22,
        "END" => 0x23,
        "HOME" => 0x24,
        "LEFT" | "ARROW_LEFT" => 37,
        "UP" | "ARROW_UP" => 38,
        "RIGHT" | "ARROW_RIGHT" => 39,
        "DOWN" | "ARROW_DOWN" => 40,
        "INSERT" | "INS" => 0x2D,
        "DELETE" | "DEL" => 0x2E,
        "NUM0" | "NUMPAD0" => 0x60,
        "NUM1" | "NUMPAD1" => 0x61,
        "NUM2" | "NUMPAD2" => 0x62,
        "NUM3" | "NUMPAD3" => 0x63,
        "NUM4" | "NUMPAD4" => 0x64,
        "NUM5" | "NUMPAD5" => 0x65,
        "NUM6" | "NUMPAD6" => 0x66,
        "NUM7" | "NUMPAD7" => 0x67,
        "NUM8" | "NUMPAD8" => 0x68,
        "NUM9" | "NUMPAD9" => 0x69,
        "NUMMULTIPLY" | "NUMPADMULTIPLY" => 0x6A,
        "NUMADD" | "NUMPADADD" | "NUMPLUS" => 0x6B,
        "NUMSUBTRACT" | "NUMPADSUBTRACT" | "NUMMINUS" => 0x6D,
        "NUMDECIMAL" | "NUMPADDECIMAL" => 0x6E,
        "NUMDIVIDE" | "NUMPADDIVIDE" => 0x6F,
        "F1" => 0x70,
        "F2" => 0x71,
        "F3" => 0x72,
        "F4" => 0x73,
        "F5" => 0x74,
        "F6" => 0x75,
        "F7" => 0x76,
        "F8" => 0x77,
        "F9" => 0x78,
        "F10" => 0x79,
        "F11" => 0x7A,
        "F12" => 0x7B,
        "SEMICOLON" => 0xBA,
        "EQUALS" | "PLUS" => 0xBB,
        "COMMA" => 0xBC,
        "MINUS" => 0xBD,
        "PERIOD" | "DOT" => 0xBE,
        "SLASH" => 0xBF,
        "GRAVE" | "TILDE" => 0xC0,
        "LBRACKET" => 0xDB,
        "BACKSLASH" => 0xDC,
        "RBRACKET" => 0xDD,
        "QUOTE" | "APOSTROPHE" => 0xDE,
        _ => return None,
    })
}

pub(crate) fn vk_name(vk: u8) -> String {
    if vk.is_ascii_uppercase() || vk.is_ascii_digit() {
        return (vk as char).to_string();
    }
    match vk {
        1 => "Mouse1".to_owned(),
        2 => "Mouse2".to_owned(),
        4 => "Mouse3".to_owned(),
        5 => "Mouse4".to_owned(),
        6 => "Mouse5".to_owned(),
        WHEEL_UP => "WheelUp".to_owned(),
        WHEEL_DOWN => "WheelDown".to_owned(),
        8 => "Backspace".to_owned(),
        9 => "Tab".to_owned(),
        13 => "Enter".to_owned(),
        16 => "Shift".to_owned(),
        0xA0 => "LShift".to_owned(),
        0xA1 => "RShift".to_owned(),
        17 => "Ctrl".to_owned(),
        0xA2 => "LCtrl".to_owned(),
        0xA3 => "RCtrl".to_owned(),
        18 => "Alt".to_owned(),
        0xA4 => "LAlt".to_owned(),
        0xA5 => "RAlt".to_owned(),
        0x14 => "CapsLock".to_owned(),
        27 => "Esc".to_owned(),
        32 => "Space".to_owned(),
        0x21 => "PageUp".to_owned(),
        0x22 => "PageDown".to_owned(),
        0x23 => "End".to_owned(),
        0x24 => "Home".to_owned(),
        37 => "Left".to_owned(),
        38 => "Up".to_owned(),
        39 => "Right".to_owned(),
        40 => "Down".to_owned(),
        0x2D => "Insert".to_owned(),
        0x2E => "Delete".to_owned(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x6A => "NumMultiply".to_owned(),
        0x6B => "NumAdd".to_owned(),
        0x6D => "NumSubtract".to_owned(),
        0x6E => "NumDecimal".to_owned(),
        0x6F => "NumDivide".to_owned(),
        0x70..=0x7B => format!("F{}", vk - 0x6F),
        0xBA => "Semicolon".to_owned(),
        0xBB => "Equals".to_owned(),
        0xBC => "Comma".to_owned(),
        0xBD => "Minus".to_owned(),
        0xBE => "Period".to_owned(),
        0xBF => "Slash".to_owned(),
        0xC0 => "Grave".to_owned(),
        0xDB => "LBracket".to_owned(),
        0xDC => "Backslash".to_owned(),
        0xDD => "RBracket".to_owned(),
        0xDE => "Quote".to_owned(),
        _ => format!("0x{vk:02X}"),
    }
}

fn upsert_ini_key(text: &str, key_name: &str, aliases: &[&str], value: &str) -> String {
    let matches_target = |k: &str| {
        k.eq_ignore_ascii_case(key_name) || aliases.iter().any(|a| k.eq_ignore_ascii_case(a))
    };
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out_lines: Vec<String> = Vec::new();
    let mut replaced = false;
    for raw_line in text.trim_start_matches('\u{FEFF}').lines() {
        let code = raw_line.split('#').next().unwrap_or("").trim();
        if !code.is_empty()
            && let Some((lhs, _)) = code.split_once('=')
            && matches_target(lhs.trim())
        {
            if !replaced {
                out_lines.push(format!("{key_name} = {value}"));
                replaced = true;
            }
            continue;
        }
        out_lines.push(raw_line.to_owned());
    }
    if !replaced {
        out_lines.push(format!("{key_name} = {value}"));
    }
    let mut joined = out_lines.join(eol);
    joined.push_str(eol);
    joined
}

fn save_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("ini.new");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// Imports the portable launcher's old controls without changing its file. The
/// new native mouse, menu mouse, and action bridge keep Vodka's own defaults.
fn import_legacy_controls(file: &str) -> Result<String, String> {
    let mut entries = BTreeMap::new();
    for (i, line) in file.trim_start_matches('\u{FEFF}').lines().enumerate() {
        let line = line.split([';', '#']).next().unwrap_or("").trim();
        if line.is_empty() || (line.starts_with('[') && line.ends_with(']')) {
            continue;
        }
        let (name, value) = line
            .split_once('=')
            .ok_or_else(|| format!("controls.ini line {}: {line}", i + 1))?;
        entries.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
    }
    // Original controls.ini and Darner aliases resolve by first-present name,
    // including an explicit unbind, rather than merging two competing actions.
    for (canonical, names) in [
        ("sprint", &["a", "sprint"][..]), ("jump", &["x", "jump", "melee"]),
        ("reload", &["b", "reload"]), ("enter_vehicle", &["y", "enter_vehicle"]),
        ("weapon_wheel", &["lb", "weapon_wheel"]), ("cover", &["rb", "cover"]),
        ("crouch", &["ls", "crouch"]), ("look_behind", &["rs", "look_behind"]),
        ("menu", &["menu", "start"]), ("view", &["view", "back", "select"]),
        ("dpad_up", &["dpadup", "dpad_up"]), ("dpad_down", &["dpaddown", "dpad_down"]),
        ("dpad_left", &["dpadleft", "dpad_left"]), ("dpad_right", &["dpadright", "dpad_right"]),
        ("move_up", &["moveup", "move_up"]), ("move_down", &["movedown", "move_down"]),
        ("move_left", &["moveleft", "move_left"]), ("move_right", &["moveright", "move_right"]),
        ("right_stick_mouse", &["rightstickmouse", "right_stick_mouse"]),
        ("flight_throttle_up", &["flight_throttle_up", "flightthrottleup"]),
        ("flight_throttle_down", &["flight_throttle_down", "flightthrottledown"]),
        ("flight_yaw_left", &["flight_yaw_left", "flightyawleft"]),
        ("flight_yaw_right", &["flight_yaw_right", "flightyawright"]),
        ("flight_pitch_down", &["flight_pitch_down", "flightpitchdown"]),
        ("flight_pitch_up", &["flight_pitch_up", "flightpitchup"]),
        ("flight_roll_left", &["flight_roll_left", "flightrollleft"]),
        ("flight_roll_right", &["flight_roll_right", "flightrollright"]),
        ("flight_fire", &["flight_fire", "flightfire"]), ("flight_gear", &["flight_gear", "flightgear"]),
    ] {
        if let Some(value) = names.iter().find_map(|name| entries.get(*name).cloned()) {
            entries.insert(canonical.to_owned(), value);
        }
    }
    let classic = entries
        .get("profile")
        .is_some_and(|v| v.eq_ignore_ascii_case("classic"));
    let custom = entries.get("profile").is_some_and(|value| value.eq_ignore_ascii_case("custom"));
    let binding_names = ["sprint", "confirm", "jump", "reload", "cancel", "enter_vehicle", "interact", "weapon_wheel", "cover", "crouch", "look_behind", "menu", "pause", "view", "map", "camera", "focus", "move_up", "move_down", "move_left", "move_right", "dpad_up", "dpad_down", "dpad_left", "dpad_right", "lt", "rt", "aim_key", "shoot_key", "walk", "horn", "radio_wheel", "headlights", "handbrake", "left_stick_drag", "right_stick_drag"];
    let bare_preset = !custom && !binding_names.iter().any(|name| entries.contains_key(*name))
        && !entries.keys().any(|name| name.starts_with("flight_"));
    if bare_preset && classic {
        for (name, value) in [("walk", "G"), ("horn", "G"), ("radio_wheel", "Q"), ("headlights", "H")] {
            entries.insert(name.to_owned(), value.to_owned());
        }
    }
    if !custom {
        let saved_claims: Vec<u8> = entries.iter().filter(|(name, _)| {
            name.starts_with("flight_") || matches!(name.as_str(), "left_stick_drag" | "right_stick_drag")
        }).filter_map(|(_, value)| key_list(value)).flatten().collect();
        let walk = entries.get("walk").and_then(|value| key_list(value)).unwrap_or_default();
        for (name, value) in [
            ("left_stick_drag", if classic { "Mouse4" } else { "Comma" }),
            ("right_stick_drag", if classic { "Mouse5" } else { "Period" }),
            ("flight_throttle_up", "W, NumAdd"), ("flight_throttle_down", "S, NumSubtract"),
            ("flight_yaw_left", "A"), ("flight_yaw_right", "D"),
            ("flight_pitch_down", "Num8"), ("flight_pitch_up", "Num5"),
            ("flight_roll_left", "Num4"), ("flight_roll_right", "Num6"),
            ("flight_fire", "Space"), ("flight_gear", "G"),
        ] {
            if entries.contains_key(name) { continue; }
            let keys = key_list(value).expect("the original preset's keys parse");
            let keys: Vec<u8> = keys.into_iter().filter(|key| classic || (!saved_claims.contains(key)
                && (name.starts_with("flight_") || !walk.contains(key)))).collect();
            if !keys.is_empty() {
                entries.insert(name.to_owned(), keys.into_iter().map(vk_name).collect::<Vec<_>>().join(", "));
            }
        }
    }
    let groups: &[(&str, &[(&str, &str)])] = &[
        ("MoveUp", &[("move_up", "W")]),
        ("MoveDown", &[("move_down", "S")]),
        ("MoveLeft", &[("move_left", "A")]),
        ("MoveRight", &[("move_right", "D")]),
        ("A", &[("sprint", if custom { "Shift" } else { "Space" }), ("confirm", "Enter")]),
        ("B", &[("reload", if custom { "R" } else { "Ctrl" }), ("cancel", "Backspace")]),
        (
            "X",
            &[
                ("jump", if custom { "Space" } else if classic { "Mouse3, B" } else { "R" }),
                ("camera", if classic || custom { "none" } else { "V" }),
            ],
        ),
        ("Y", &[("enter_vehicle", if custom { "F" } else { "F, E" })]),
        ("LB", &[("weapon_wheel", "Tab")]),
        ("RB", &[("cover", "Q")]),
        ("LS", &[("crouch", if custom { "Ctrl" } else { "Shift" })]),
        ("RS", &[("look_behind", "C")]),
        ("Menu", &[("menu", "Esc"), ("pause", "P"), ("map", if custom { "M" } else { "none" })]),
        ("View", &[("view", if custom { "V" } else if classic { "V, M" } else { "M" })]),
        (
            "DpadUp",
            &[("dpad_up", if classic { "Up, T" } else { "Up" })],
        ),
        (
            "DpadDown",
            &[
                ("dpad_down", "Down"),
                ("camera", if classic || custom { "none" } else { "V" }),
            ],
        ),
        ("DpadLeft", &[("dpad_left", "Left")]),
        (
            "DpadRight",
            &[("dpad_right", "Right"), ("interact", if custom { "E" } else { "none" })],
        ),
        ("RT", &[("rt", "Mouse1"), ("shoot_key", "X")]),
        ("LT", &[("lt", "Mouse2"), ("aim_key", "Z")]),
    ];
    let mut text = DEFAULT_BINDINGS_INI.to_owned();
    text = upsert_ini_key(
        &text,
        "LegacyProfile",
        &[],
        entries.get("profile").map_or("modern", String::as_str),
    );
    for source in [
        "wheel_invert",
        "walk",
        "walk_scale",
        "ads_sensitivity",
        "left_stick_drag",
        "right_stick_drag",
        "stick_drag_range",
        "flight_mouse",
        "horn",
        "radio_wheel",
    ]
    .into_iter()
    .chain(LEGACY_FLIGHT)
    {
        if let Some(value) = entries.get(source) {
            text = upsert_ini_key(&text, &format!("Legacy_{source}"), &[], value);
        }
    }
    if let Some(value) = entries.get("lmb_melee") {
        flag(value).ok_or_else(|| format!("controls.ini: invalid lmb_melee={value}"))?;
        text = upsert_ini_key(&text, "LegacyLmbMelee", &[], value);
    }
    for &(name, sources) in groups {
        let mut keys = Vec::new();
        for &(source, default) in sources {
            let value = entries.get(source).map_or(default, String::as_str);
            if is_unbound(value) {
                continue;
            }
            for raw in value.split(',') {
                let vk =
                    key(raw).ok_or_else(|| format!("controls.ini: invalid {source}={value}"))?;
                if !keys.contains(&vk) {
                    keys.push(vk);
                }
            }
        }
        let value = if keys.is_empty() {
            "none".to_owned()
        } else {
            keys.into_iter().map(vk_name).collect::<Vec<_>>().join(", ")
        };
        text = upsert_ini_key(&text, name, &[], &value);
    }
    // The historic Sprint entry is a physical A binding, not Vodka's optional
    // automatic sprint. Preserve that distinction during import.
    text = upsert_ini_key(&text, "Sprint", &[], "none");
    for (source, target) in [
        ("invert_y", "InvertY"),
        ("keyboard_driving", "KeyboardDriving"),
        ("vehicle_auto_center", "VehicleAutoCenter"),
        ("focus", "Focus"),
        ("handbrake", "Handbrake"),
        ("right_stick_mouse", "RightStickMouse"),
        ("headlights", "VehicleDuck"),
        ("prompts", "Prompts"),
        ("flight_yaw_left", "AircraftYawLeft"),
        ("flight_yaw_right", "AircraftYawRight"),
    ] {
        if let Some(value) = entries.get(source) {
            text = upsert_ini_key(&text, target, &[], value);
        }
    }
    text = upsert_ini_key(&text, "Focus", &[], entries.get("focus").map_or("CapsLock", String::as_str));
    // Original numeric shortcuts always supplement the directional bindings.
    let parsed = parse(&text)?;
    for (name, bit, digit) in [("DpadUp", UP, b'1'), ("DpadDown", DOWN, b'2'), ("DpadLeft", LEFT, b'3'), ("DpadRight", RIGHT, b'4')] {
        let mut keys: Vec<u8> = parsed.buttons.iter().filter(|(_, bound)| *bound == bit).map(|(key, _)| *key).collect();
        if !keys.contains(&digit) { keys.push(digit); }
        text = upsert_ini_key(&text, name, &[], &keys.into_iter().map(vk_name).collect::<Vec<_>>().join(", "));
    }
    // A keyboard trigger keeps the physical mouse button; a rebound mouse
    // trigger takes its place, exactly as the old trigger_for_seat did.
    for (name, aliases, fallback, mouse) in [("RT", &["rt", "shoot_key"][..], b'X', 1u8), ("LT", &["lt", "aim_key"][..], b'Z', 2u8)] {
        let mut keys = aliases.iter().find_map(|name| entries.get(*name))
            .map(|value| key_list(value).ok_or_else(|| format!("controls.ini: invalid {name} binding")))
            .transpose()?.unwrap_or_else(|| vec![fallback]);
        if !keys.iter().any(|key| is_mouse_button(*key)) && !keys.contains(&mouse) { keys.insert(0, mouse); }
        text = upsert_ini_key(&text, name, &[], &if keys.is_empty() { "none".to_owned() } else { keys.into_iter().map(vk_name).collect::<Vec<_>>().join(", ") });
    }
    let parsed = parse(&text)?;
    for (name, bit, mouse) in [("RS", RIGHT_STICK, 4u8), ("LB", LEFT_SHOULDER, 5u8), ("RB", RIGHT_SHOULDER, 6u8)] {
        let claimed = parsed.buttons.iter().any(|(key, _)| *key == mouse)
            || parsed.axes[..6].iter().any(|keys| keys.contains(&mouse))
            || parsed.focus.contains(&mouse) || parsed.legacy.walk.contains(&mouse)
            || parsed.legacy.left_stick_drag.contains(&mouse) || parsed.legacy.right_stick_drag.contains(&mouse)
            || parsed.right_stick_mouse == mouse;
        if !claimed {
            let mut keys: Vec<u8> = parsed.buttons.iter().filter(|(_, bound)| *bound == bit).map(|(key, _)| *key).collect();
            keys.push(mouse);
            text = upsert_ini_key(&text, name, &[], &keys.into_iter().map(vk_name).collect::<Vec<_>>().join(", "));
        }
    }
    // Controls.ini's sensitivity was a multiplier, not radians/count.
    if let Some(value) = entries.get("sensitivity") {
        let multiplier = value
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
            .ok_or_else(|| format!("controls.ini: invalid sensitivity={value}"))?;
        text = upsert_ini_key(
            &text,
            "AimSensitivity",
            &[],
            &(0.0015 * multiplier).to_string(),
        );
        text = upsert_ini_key(&text, "Sensitivity", &[], &(0.135 * multiplier).to_string());
    }
    parse(&text)?;
    Ok(text)
}

fn modern_default_bindings() -> String {
    import_legacy_controls("profile = modern\n").expect("the original Modern PC preset imports")
}

/// Reads BOM-prefixed UTF-16 profiles made by Windows PowerShell as well as UTF-8.
fn read_legacy_controls(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if let Some(rest) = bytes
        .strip_prefix(&[0xff, 0xfe])
        .or_else(|| bytes.strip_prefix(&[0xfe, 0xff]))
    {
        if rest.len() % 2 != 0 {
            return Err("controls.ini has a truncated UTF-16 character".to_owned());
        }
        let little = bytes.starts_with(&[0xff, 0xfe]);
        let words = rest.chunks_exact(2).map(|b| {
            if little {
                u16::from_le_bytes([b[0], b[1]])
            } else {
                u16::from_be_bytes([b[0], b[1]])
            }
        });
        return String::from_utf16(&words.collect::<Vec<_>>()).map_err(|e| e.to_string());
    }
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

fn parse(file: &str) -> Result<Bindings, String> {
    parse_bindings(file, false)
}

fn parse_bindings(file: &str, live: bool) -> Result<Bindings, String> {
    let mut recognized = 0usize;
    let mut b = Bindings {
        enabled: true,
        buttons: Vec::new(),
        axes: Default::default(),
        sensitivity: 0.045,
        sprint: Vec::new(),
        sprint_mode: SprintMode::default(),
        aim: AimSettings::default(),
        vehicle: VehicleSettings::default(),
        native_actions: NativeActionSettings::default(),
        prompts: PromptMode::default(),
        focus: vec![0x14],
        handbrake: 0x20,
        vehicle_duck: Vec::new(),
        aircraft_yaw_left: b'Q',
        aircraft_yaw_right: b'E',
        right_stick_mouse: 0x12,
        legacy: LegacyControls {
            lmb_melee: std::env::var("LARP_LMB_MELEE").ok().and_then(|value| flag(&value)).unwrap_or(false),
            ..LegacyControls::default()
        },
    };
    let mut focus_explicit = false;
    let mut duck_explicit = false;
    for (i, line) in file.trim_start_matches('\u{FEFF}').lines().enumerate() {
        let line = line.split(['#', ';']).next().unwrap_or("").trim();
        if line.is_empty() || (line.starts_with('[') && line.ends_with(']')) {
            continue;
        }
        let err = || format!("line {}: {}", i + 1, line);
        let (out, input) = line.split_once('=').ok_or_else(err)?;
        let out = out.trim();
        recognized += 1;
        if out.eq_ignore_ascii_case("LegacyLmbMelee") || out.eq_ignore_ascii_case("Legacy_lmb_melee")
            || out.eq_ignore_ascii_case("lmb_melee")
        {
            b.legacy.lmb_melee = flag(input).ok_or_else(err)?;
            continue;
        }
        if out.eq_ignore_ascii_case("LegacyProfile") {
            let profile = input.trim().to_ascii_lowercase();
            if !matches!(profile.as_str(), "modern" | "classic" | "custom") {
                return Err(err());
            }
            b.legacy.profile = Some(profile);
            continue;
        }
        if out.to_ascii_lowercase().starts_with("legacy_") {
            let name = out[7..].to_ascii_lowercase();
            let number = |low, high| {
                input
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite() && (low..=high).contains(v))
                    .ok_or_else(err)
            };
            match name.as_str() {
                "wheel_invert" => b.legacy.wheel_invert = flag(input).ok_or_else(err)?,
                "flight_mouse" => b.legacy.flight_mouse = flag(input).ok_or_else(err)?,
                "walk" => b.legacy.walk = key_list(input).ok_or_else(err)?,
                "walk_scale" => b.legacy.walk_scale = Some(number(0.1, 1.0)?),
                "ads_sensitivity" => b.legacy.ads_sensitivity = Some(number(0.1, 2.0)?),
                "left_stick_drag" => b.legacy.left_stick_drag = key_list(input).ok_or_else(err)?,
                "right_stick_drag" => {
                    b.legacy.right_stick_drag = key_list(input).ok_or_else(err)?
                }
                "stick_drag_range" => b.legacy.stick_drag_range = Some(number(50.0, 5000.0)?),
                "horn" => b.legacy.horn = key_list(input).ok_or_else(err)?,
                "radio_wheel" => b.legacy.radio_wheel = key_list(input).ok_or_else(err)?,
                _ => {
                    let index = LEGACY_FLIGHT
                        .iter()
                        .position(|&key| key == name)
                        .ok_or_else(err)?;
                    b.legacy.flight[index] = Some(key_list(input).ok_or_else(err)?);
                }
            }
            continue;
        }
        if out.eq_ignore_ascii_case("Enabled") {
            b.enabled = flag(input).ok_or_else(err)?;
            continue;
        }
        if out.eq_ignore_ascii_case("Sensitivity") {
            b.sensitivity =
                input.trim().parse::<f32>().ok().filter(|s| s.is_finite() && *s > 0.0).ok_or_else(err)?;
            continue;
        }
        if out.eq_ignore_ascii_case("AimSensitivity") || out.eq_ignore_ascii_case("MouseSensitivity") {
            b.aim.sensitivity = Some(
                input.trim().parse::<f32>().ok().filter(|s| s.is_finite() && *s > 0.0).ok_or_else(err)?,
            );
            continue;
        }
        if out.eq_ignore_ascii_case("NativeAim") {
            b.aim.native = flag(input).ok_or_else(err)?;
            continue;
        }
        if out.eq_ignore_ascii_case("MenuMouse") {
            b.aim.menus = flag(input).ok_or_else(err)?;
            continue;
        }
        if out.eq_ignore_ascii_case("SprintMode") {
            b.sprint_mode = SprintMode::parse(input).ok_or_else(err)?;
            continue;
        }
        if out.eq_ignore_ascii_case("InvertY") {
            b.aim.invert_y = flag(input).ok_or_else(err)?;
            continue;
        }
        if out.eq_ignore_ascii_case("Prompts") {
            b.prompts = PromptMode::parse(input).ok_or_else(err)?;
            continue;
        }
        if out.eq_ignore_ascii_case("KeyboardDriving") || out.eq_ignore_ascii_case("keyboard_driving") {
            b.vehicle.keyboard_driving = flag(input).ok_or_else(err)?;
            continue;
        }
        if out.eq_ignore_ascii_case("VehicleAutoCenter") || out.eq_ignore_ascii_case("vehicle_auto_center") {
            b.vehicle.auto_center = AutoCenterMode::parse(input).ok_or_else(err)?;
            continue;
        }
        if out.eq_ignore_ascii_case("NativeActions") || out.eq_ignore_ascii_case("native_actions") {
            b.native_actions.enabled = flag(input).ok_or_else(err)?;
            continue;
        }
        if out.eq_ignore_ascii_case("WheelWeaponSwitch") || out.eq_ignore_ascii_case("wheel_weapon_switch") {
            b.native_actions.wheel_weapon_switch = flag(input).ok_or_else(err)?;
            continue;
        }
        if out.eq_ignore_ascii_case("Headlights") || out.eq_ignore_ascii_case("headlights") {
            b.native_actions.headlights = if is_unbound(input) { 0 } else { key(input).ok_or_else(err)? };
            continue;
        }
        if out.eq_ignore_ascii_case("QuickThrow") || out.eq_ignore_ascii_case("quick_throw") {
            b.native_actions.quick_throw = if is_unbound(input) { 0 } else { key(input).ok_or_else(err)? };
            continue;
        }
        if out.eq_ignore_ascii_case("SwitchShoulder") || out.eq_ignore_ascii_case("switch_shoulder") {
            b.native_actions.switch_shoulder = if is_unbound(input) { 0 } else { key(input).ok_or_else(err)? };
            continue;
        }
        if out.eq_ignore_ascii_case("Dive") || out.eq_ignore_ascii_case("dive") {
            b.native_actions.dive = if is_unbound(input) { 0 } else { key(input).ok_or_else(err)? };
            continue;
        }
        if out.eq_ignore_ascii_case("VehicleAim") || out.eq_ignore_ascii_case("vehicle_aim") {
            b.native_actions.vehicle_aim = if is_unbound(input) { 0 } else { key(input).ok_or_else(err)? };
            continue;
        }
        if out.eq_ignore_ascii_case("Focus") {
            if !focus_explicit {
                b.focus.clear();
                focus_explicit = true;
            }
            if !is_unbound(input) {
                let keys = input.split(',').map(|k| key(k).ok_or_else(err)).collect::<Result<Vec<_>, _>>()?;
                b.focus.extend(keys);
            }
            continue;
        }
        if out.eq_ignore_ascii_case("Handbrake") {
            b.handbrake = if is_unbound(input) { 0 } else { key(input).ok_or_else(err)? };
            continue;
        }
        if out.eq_ignore_ascii_case("VehicleDuck") || out.eq_ignore_ascii_case("vehicle_duck") {
            b.vehicle_duck = key_list(input).ok_or_else(err)?;
            duck_explicit = true;
            continue;
        }
        if out.eq_ignore_ascii_case("AircraftYawLeft")
            || out.eq_ignore_ascii_case("aircraft_yaw_left")
            || out.eq_ignore_ascii_case("YawLeft")
        {
            b.aircraft_yaw_left = if is_unbound(input) { 0 } else { key(input).ok_or_else(err)? };
            continue;
        }
        if out.eq_ignore_ascii_case("AircraftYawRight")
            || out.eq_ignore_ascii_case("aircraft_yaw_right")
            || out.eq_ignore_ascii_case("YawRight")
        {
            b.aircraft_yaw_right = if is_unbound(input) { 0 } else { key(input).ok_or_else(err)? };
            continue;
        }
        if out.eq_ignore_ascii_case("RightStickMouse") || out.eq_ignore_ascii_case("right_stick_mouse") {
            b.right_stick_mouse = if is_unbound(input) { 0 } else { key(input).ok_or_else(err)? };
            continue;
        }
        let target_is_sprint = out.eq_ignore_ascii_case("Sprint");
        let target_btn = BUTTONS.iter().find(|(name, _)| name.eq_ignore_ascii_case(out)).map(|(_, bit)| *bit);
        let target_axis = AXES.iter().position(|s| s.eq_ignore_ascii_case(out));
        if !target_is_sprint && target_btn.is_none() && target_axis.is_none() {
            recognized -= 1;
            tracing::warn!(line = i + 1, key = out, "bindings.ini: ignoring unknown key");
            continue;
        }
        let keys = if is_unbound(input) {
            Vec::new()
        } else {
            input.split(',').map(|k| key(k).ok_or_else(err)).collect::<Result<Vec<_>, _>>()?
        };
        if target_is_sprint {
            b.sprint.extend(keys);
        } else if let Some(bit) = target_btn {
            b.buttons.extend(keys.into_iter().map(|k| (k, bit)));
        } else if let Some(index) = target_axis {
            b.axes[index].extend(keys);
        }
    }
    // Upgrade bindings already imported by an earlier portable version.
    // An explicit unbound VehicleDuck remains unbound; native profiles gain no key.
    if !duck_explicit && b.legacy.profile.is_some() && b.native_actions.headlights != 0 {
        b.vehicle_duck.push(b.native_actions.headlights);
    }
    if live && recognized == 0 {
        return Err("no recognized bindings yet".to_owned());
    }
    if live && !b.enabled {
        return Err("disabling keyboard input requires a game restart".to_owned());
    }
    Ok(b)
}

struct LiveStore {
    path: PathBuf,
    // Serialize writers separately. Polls refreshing their snapshot never wait on file I/O.
    raw_text: Mutex<String>,
    bindings: Mutex<Arc<Bindings>>,
}

/// Resolves an existing `bindings.ini` (env override -> package root -> exe dir ->
/// `%LOCALAPPDATA%\larp`), or picks where to auto-create one when none exists.
fn resolve_bindings_path(
    env_path: Option<PathBuf>,
    exe_dir: Option<&Path>,
    local_app_data: Option<&Path>,
) -> (PathBuf, bool) {
    if let Some(p) = env_path
        && !p.as_os_str().is_empty()
    {
        let exists = p.is_file();
        return (p, exists);
    }
    let in_bin_dir = exe_dir
        .and_then(|d| d.file_name())
        .is_some_and(|n| n.eq_ignore_ascii_case("bin"));
    let parent_root = if in_bin_dir { exe_dir.and_then(|d| d.parent()) } else { None };
    let mut candidates: Vec<PathBuf> = Vec::with_capacity(4);
    if let Some(root) = parent_root {
        candidates.push(root.join("bindings.ini"));
    }
    if let Some(dir) = exe_dir {
        candidates.push(dir.join("bindings.ini"));
    }
    if let Some(lad) = local_app_data {
        candidates.push(lad.join("larp").join("bindings.ini"));
    }
    for cand in &candidates {
        if cand.is_file() {
            return (cand.clone(), true);
        }
    }
    // None exist yet: prefer package root if `larp.exe` lives in `bin\` beside
    // `options.ini` or `series-x.cmd`, else beside `larp.exe`, else `%LOCALAPPDATA%\larp`.
    if let Some(root) = parent_root
        && (root.join("options.ini").is_file() || root.join("series-x.cmd").is_file())
    {
        return (root.join("bindings.ini"), false);
    }
    if let Some(dir) = exe_dir {
        return (dir.join("bindings.ini"), false);
    }
    if let Some(lad) = local_app_data {
        return (lad.join("larp").join("bindings.ini"), false);
    }
    (PathBuf::from("bindings.ini"), false)
}

/// Seeds a missing native file. Failed legacy reads/imports stay in memory so
/// repairing the original controls lets the next startup retry the import.
fn seed_bindings(path: &mut PathBuf, legacy_path: Option<&Path>, fallback_base: Option<&Path>) -> String {
    let seed = match legacy_path {
        Some(source) => match read_legacy_controls(source).and_then(|text| import_legacy_controls(&text)) {
            Ok(text) => {
                tracing::info!(file = %source.display(), "mouse and keyboard: importing legacy controls into bindings.ini");
                text
            }
            Err(error) => {
                tracing::warn!(file = %source.display(), "mouse and keyboard: legacy controls import failed ({error}); using Modern defaults in memory and retrying next startup");
                return modern_default_bindings();
            }
        },
        None => modern_default_bindings(),
    };
    if let Err(e) = save_atomic(path, &seed) {
        if let Some(base) = fallback_base {
            let fallback = base.join("larp").join("bindings.ini");
            if save_atomic(&fallback, &seed).is_ok() {
                *path = fallback;
                tracing::info!(file = %path.display(), "mouse and keyboard: created bindings.ini");
            } else {
                tracing::warn!(file = %path.display(), "mouse and keyboard: could not create bindings.ini ({e}); using bindings in memory");
            }
        } else {
            tracing::warn!(file = %path.display(), "mouse and keyboard: could not create bindings.ini ({e}); using bindings in memory");
        }
    } else {
        tracing::info!(file = %path.display(), "mouse and keyboard: created bindings.ini");
    }
    seed
}

fn fallback_base() -> Option<PathBuf> {
    std::env::var_os("LARP_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
}

fn configured_path() -> (PathBuf, bool) {
    let native_path = std::env::var_os("LARP_MNK_BINDINGS").filter(|v| !v.is_empty()).map(PathBuf::from);
    let legacy_path = std::env::var_os("LARP_CONTROLS_INI").filter(|v| !v.is_empty()).map(PathBuf::from);
    let env_path = native_path.or_else(|| legacy_path.as_ref().filter(|p| p.is_file()).map(|p| p.with_file_name("bindings.ini")));
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    resolve_bindings_path(env_path, exe_dir.as_deref(), fallback_base().as_deref())
}

fn controller_prompts(b: &Bindings) -> PromptMode {
    match b.prompts {
        PromptMode::Keys => PromptMode::Auto,
        other => other,
    }
}

fn controller_prompt_file(native: &Path, exists: bool, legacy: Option<&Path>) -> PromptMode {
    let text = if exists {
        std::fs::read_to_string(native).ok()
    } else {
        legacy.and_then(|path| read_legacy_controls(path).ok())
            .and_then(|text| import_legacy_controls(&text).ok())
    };
    text.and_then(|text| parse(&text).ok()).map_or(PromptMode::Auto, |b| controller_prompts(&b))
}

fn store() -> Option<&'static LiveStore> {
    static STORE: OnceLock<Option<LiveStore>> = OnceLock::new();
    STORE
        .get_or_init(|| {
            if std::env::var("LARP_MNK")
                .ok()
                .and_then(|v| flag(&v))
                == Some(false)
            {
                tracing::info!("mouse and keyboard: off (LARP_MNK=0)");
                return None;
            }
            let legacy_path = std::env::var_os("LARP_CONTROLS_INI").filter(|v| !v.is_empty()).map(PathBuf::from);
            let (mut path, exists) = configured_path();
            let raw_text = if exists {
                match std::fs::read_to_string(&path) {
                    Ok(s) => s,
                    Err(e) => {
                        tracing::warn!(file = %path.display(), "mouse and keyboard: off, bindings.ini does not read: {e}");
                        return None;
                    }
                }
            } else {
                seed_bindings(&mut path, legacy_path.as_deref(), fallback_base().as_deref())
            };
            match parse(&raw_text) {
                Ok(b) if !b.enabled => {
                    tracing::info!(file = %path.display(), "mouse and keyboard: off (Enabled = 0 in bindings.ini)");
                    None
                }
                Ok(b) => {
                    tracing::info!(
                        file = %path.display(),
                        buttons = b.buttons.len(),
                        sensitivity = b.sensitivity,
                        sprint = ?b.sprint_mode,
                        "mouse and keyboard: on, as bindings.ini binds them"
                    );
                    watch_bindings();
                    Some(LiveStore {
                        path,
                        raw_text: Mutex::new(raw_text),
                        bindings: Mutex::new(Arc::new(b)),
                    })
                }
                Err(e) => {
                    tracing::warn!(file = %path.display(), "mouse and keyboard: off, bindings.ini failed to parse: {e}");
                    None
                }
            }
        })
        .as_ref()
}

/// Thread-local cached bindings snapshot (never locks `store()` on the 8 ms poll
/// unless the file or in-game controls changed).
fn load_bindings() -> Option<Arc<Bindings>> {
    let live = store()?;
    thread_local! {
        static CACHE: std::cell::RefCell<Option<(u64, Arc<Bindings>)>> = const { std::cell::RefCell::new(None) };
    }
    let rev = CONFIG_REV.load(Acquire);
    CACHE.with(|cell| {
        if let Some((cached_rev, ref b)) = *cell.borrow()
            && cached_rev == rev
        {
            return Some(Arc::clone(b));
        }
        let guard = live.bindings.lock().unwrap_or_else(|e| e.into_inner());
        let b = Arc::clone(&guard);
        let cur_rev = CONFIG_REV.load(Acquire);
        drop(guard);
        *cell.borrow_mut() = Some((cur_rev, Arc::clone(&b)));
        Some(b)
    })
}

impl LiveStore {
    // Called with the writer lock held. Release the new revision only after the
    // snapshot and the settings read directly by native hooks are ready.
    fn publish(&self, raw: &mut String, text: String, b: Bindings) {
        *raw = text;
        let mut snapshot = self.bindings.lock().unwrap_or_else(|e| e.into_inner());
        if b.aim.sensitivity != snapshot.aim.sensitivity {
            crate::mouselook::set_sensitivity(b.aim.sensitivity.unwrap_or(DEFAULT_AIM_SENSITIVITY));
        }
        crate::mouselook::set_invert_y(b.aim.invert_y);
        crate::vehicle::set_keyboard_driving(b.vehicle.keyboard_driving);
        crate::vehicle::set_auto_center_mode(b.vehicle.auto_center);
        *snapshot = Arc::new(b);
        CONFIG_REV.fetch_add(1, Release);
    }
}

// A missing file interrupts the sequence. Two equal reads debounce editor saves
// without relying on timestamp granularity or file length.
#[derive(Default)]
struct BindingWatch {
    revision: u64,
    previous: Option<String>,
    pending: bool,
}

impl BindingWatch {
    fn observe(&mut self, revision: u64, text: Option<String>) -> Option<&str> {
        // A quick external undo can match the previous poll even though an
        // in-game save changed the live settings in between.
        if revision != self.revision || text != self.previous {
            self.revision = revision;
            self.pending = text.is_some();
            self.previous = text;
            return None;
        }
        if std::mem::take(&mut self.pending) {
            self.previous.as_deref()
        } else {
            None
        }
    }
}

fn watch_bindings() {
    let worker = std::thread::Builder::new().name("bindings-watch".into()).spawn(move || {
        let Some(live) = store() else { return };
        let path = &live.path;
        let mut watch = BindingWatch::default();
        loop {
            std::thread::sleep(Duration::from_millis(300));
            let revision = CONFIG_REV.load(Acquire);
            let Some(text) = watch.observe(revision, std::fs::read_to_string(path).ok()) else {
                continue;
            };
            let mut raw = live.raw_text.lock().unwrap_or_else(|e| e.into_inner());
            // If an in-game save raced this read, the next disk sample wins.
            if CONFIG_REV.load(Acquire) != revision || text == raw.as_str() {
                continue;
            }
            match parse_bindings(text, true) {
                Ok(b) => {
                    live.publish(&mut raw, text.to_owned(), b);
                    tracing::info!(file = %path.display(), "reloaded keyboard and mouse bindings");
                }
                Err(error) => tracing::warn!(%error, "keeping previous keyboard and mouse bindings"),
            }
        }
    });
    if let Err(error) = worker {
        tracing::warn!(%error, "could not watch keyboard and mouse bindings");
    }
}

// Merge F10 edits with the latest external save, even before it has been
// debounced. Never publish a new snapshot if saving failed.
fn save_edit(edit: impl FnOnce(&str) -> Result<String, String>) -> Result<PathBuf, String> {
    let live = store().ok_or("bindings.ini not active")?;
    let mut raw = live.raw_text.lock().unwrap_or_else(|e| e.into_inner());
    let disk = match std::fs::read_to_string(&live.path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => raw.clone(),
        Err(e) => return Err(e.to_string()),
    };
    let text = edit(&disk)?;
    let bindings = parse_bindings(&text, true)?;
    save_atomic(&live.path, &text).map_err(|e| e.to_string())?;
    live.publish(&mut raw, text, bindings);
    Ok(live.path.clone())
}

fn mutate_key(key_name: &str, aliases: &[&str], value: &str) -> Result<PathBuf, String> {
    save_edit(|text| {
        parse_bindings(text, true)?;
        Ok(upsert_ini_key(text, key_name, aliases, value))
    })
}

pub fn enabled() -> bool {
    store().is_some()
}

pub fn prompt_mode() -> PromptMode {
    if let Some(b) = load_bindings() {
        return b.prompts;
    }
    // Controller-only play still uses the saved icon preference. Never create a binding file here.
    static PAD_PROMPTS: OnceLock<PromptMode> = OnceLock::new();
    *PAD_PROMPTS.get_or_init(|| {
        let (path, exists) = configured_path();
        let legacy = std::env::var_os("LARP_CONTROLS_INI").filter(|v| !v.is_empty()).map(PathBuf::from);
        controller_prompt_file(&path, exists, legacy.as_deref())
    })
}

pub(crate) fn legacy_profile() -> Option<String> {
    load_bindings().and_then(|b| b.legacy.profile.clone())
}

pub(crate) fn set_prompt_mode(mode: PromptMode) -> Result<PathBuf, String> {
    mutate_key("Prompts", &[], mode.as_str())
}

/// Maps `bindings.ini` bindings to `PadControl` (first choice first) for
/// `larp_game::prompts::use_bound_keys`. Export both keyboard sticks so
/// two-stick minigames name the same axes that `eval_pad` actually sends.
pub fn bound_keys() -> Vec<(larp_core::pad::PadControl, Vec<u8>)> {
    let Some(b) = load_bindings() else {
        return Vec::new();
    };
    bound_keys_of(&b)
}

fn bound_keys_of(b: &Bindings) -> Vec<(larp_core::pad::PadControl, Vec<u8>)> {
    use larp_core::pad::PadControl as C;
    let dedup = |iter: Vec<u8>| -> Vec<u8> {
        let mut out = Vec::new();
        for vk in iter {
            if vk != 0 && vk != WHEEL_UP && vk != WHEEL_DOWN && !out.contains(&vk) {
                out.push(vk);
            }
        }
        out
    };
    let btn = |bit: u32| -> Vec<u8> {
        dedup(
            b.buttons
                .iter()
                .filter(|&&(_, bt)| bt == bit)
                .map(|&(vk, _)| vk)
                .collect(),
        )
    };
    let axis = |idx: usize| -> Vec<u8> { dedup(b.axes[idx].clone()) };
    let a_keys = if !b.sprint.is_empty() && matches!(b.sprint_mode, SprintMode::TapA | SprintMode::HoldA) {
        let mut combined = b.sprint.clone();
        combined.extend(btn(A));
        dedup(combined)
    } else {
        btn(A)
    };
    vec![
        (C::Menu, btn(MENU)),
        (C::View, btn(VIEW)),
        (C::A, a_keys),
        (C::B, btn(B)),
        (C::X, btn(X)),
        (C::Y, btn(Y)),
        (C::Up, btn(UP)),
        (C::Down, btn(DOWN)),
        (C::Left, btn(LEFT)),
        (C::Right, btn(RIGHT)),
        (C::LeftShoulder, btn(LEFT_SHOULDER)),
        (C::RightShoulder, btn(RIGHT_SHOULDER)),
        (C::LeftStick, btn(LEFT_STICK)),
        (C::RightStick, btn(RIGHT_STICK)),
        (C::LeftTrigger, axis(0)),
        (C::RightTrigger, axis(1)),
        (C::LeftStickLeft, axis(2)),
        (C::LeftStickRight, axis(3)),
        (C::LeftStickDown, axis(4)),
        (C::LeftStickUp, axis(5)),
        (C::RightStickLeft, axis(6)),
        (C::RightStickRight, axis(7)),
        (C::RightStickDown, axis(8)),
        (C::RightStickUp, axis(9)),
    ]
}

pub(crate) fn bindings_path() -> Option<PathBuf> {
    store().map(|live| live.path.clone())
}

pub(crate) fn aim_sensitivity() -> f32 {
    load_bindings()
        .and_then(|b| b.aim.sensitivity)
        .unwrap_or_else(crate::mouselook::sensitivity)
}

pub(crate) fn set_aim_sensitivity(rad: f32) -> Result<PathBuf, String> {
    let clamped = if rad.is_finite() { rad } else { DEFAULT_AIM_SENSITIVITY }.clamp(0.00005, 0.05);
    mutate_key("AimSensitivity", &["MouseSensitivity"], &clamped.to_string())
}

pub(crate) fn stick_sensitivity() -> f32 {
    load_bindings().map_or(0.135, |b| b.sensitivity)
}

pub(crate) fn set_stick_sensitivity(sens: f32) -> Result<PathBuf, String> {
    let clamped = if sens.is_finite() { sens } else { 0.135 }.clamp(0.02, 0.50);
    mutate_key("Sensitivity", &[], &format!("{clamped:.3}"))
}

pub(crate) fn invert_y() -> bool {
    load_bindings().is_some_and(|b| b.aim.invert_y)
}

pub(crate) fn set_invert_y(on: bool) -> Result<PathBuf, String> {
    mutate_key("InvertY", &[], if on { "1" } else { "0" })
}

pub(crate) fn sprint_mode() -> SprintMode {
    load_bindings().map_or_else(SprintMode::default, |b| b.sprint_mode)
}

pub(crate) fn set_sprint_mode(mode: SprintMode) -> Result<PathBuf, String> {
    mutate_key("SprintMode", &[], mode.as_str())
}

pub(crate) fn keyboard_driving_setting() -> bool {
    load_bindings().is_some_and(|b| b.vehicle.keyboard_driving)
}

pub(crate) fn set_keyboard_driving(on: bool) -> Result<PathBuf, String> {
    mutate_key("KeyboardDriving", &["keyboard_driving"], if on { "1" } else { "0" })
}

pub(crate) fn vehicle_auto_center_mode() -> AutoCenterMode {
    load_bindings().map_or_else(AutoCenterMode::default, |b| b.vehicle.auto_center)
}

pub(crate) fn set_vehicle_auto_center_mode(mode: AutoCenterMode) -> Result<PathBuf, String> {
    mutate_key("VehicleAutoCenter", &["vehicle_auto_center"], mode.as_str())
}

pub(crate) fn native_actions_enabled() -> bool {
    load_bindings().is_some_and(|b| b.native_actions.enabled)
}

pub(crate) fn set_native_actions_enabled(on: bool) -> Result<PathBuf, String> {
    mutate_key("NativeActions", &["native_actions"], if on { "1" } else { "0" })
}

pub(crate) fn wheel_weapon_switch_enabled() -> bool {
    load_bindings().is_some_and(|b| b.native_actions.wheel_weapon_switch)
}

pub(crate) fn set_wheel_weapon_switch_enabled(on: bool) -> Result<PathBuf, String> {
    mutate_key("WheelWeaponSwitch", &["wheel_weapon_switch"], if on { "1" } else { "0" })
}

pub(crate) fn format_binding(control_key: &str) -> String {
    let Some(b) = load_bindings() else {
        return "(off)".to_owned();
    };
    let fmt_list = |vks: &[u8]| -> String {
        if vks.is_empty() {
            "(unbound)".to_owned()
        } else {
            vks.iter().copied().map(vk_name).collect::<Vec<_>>().join(", ")
        }
    };
    let fmt_one = |vk: u8| -> String {
        if vk == 0 { "(unbound)".to_owned() } else { vk_name(vk) }
    };
    if control_key.eq_ignore_ascii_case("Sprint") {
        return fmt_list(&b.sprint);
    }
    if control_key.eq_ignore_ascii_case("Focus") {
        return fmt_list(&b.focus);
    }
    if control_key.eq_ignore_ascii_case("Handbrake") {
        return fmt_one(b.handbrake);
    }
    if control_key.eq_ignore_ascii_case("VehicleDuck") {
        return fmt_list(&b.vehicle_duck);
    }
    if control_key.eq_ignore_ascii_case("AircraftYawLeft") {
        return fmt_one(b.aircraft_yaw_left);
    }
    if control_key.eq_ignore_ascii_case("AircraftYawRight") {
        return fmt_one(b.aircraft_yaw_right);
    }
    if control_key.eq_ignore_ascii_case("Headlights") {
        return fmt_one(b.native_actions.headlights);
    }
    if control_key.eq_ignore_ascii_case("QuickThrow") {
        return fmt_one(b.native_actions.quick_throw);
    }
    if control_key.eq_ignore_ascii_case("SwitchShoulder") {
        return fmt_one(b.native_actions.switch_shoulder);
    }
    if control_key.eq_ignore_ascii_case("Dive") {
        return fmt_one(b.native_actions.dive);
    }
    if control_key.eq_ignore_ascii_case("VehicleAim") {
        return fmt_one(b.native_actions.vehicle_aim);
    }
    if control_key.eq_ignore_ascii_case("RightStickMouse") {
        return fmt_one(b.right_stick_mouse);
    }
    if let Some((_, bit)) = BUTTONS.iter().find(|(n, _)| n.eq_ignore_ascii_case(control_key)) {
        let vks: Vec<u8> = b.buttons.iter().filter(|&&(_, bt)| bt == *bit).map(|&(vk, _)| vk).collect();
        return fmt_list(&vks);
    }
    if let Some(idx) = AXES.iter().position(|n| n.eq_ignore_ascii_case(control_key)) {
        return fmt_list(&b.axes[idx]);
    }
    "(unknown)".to_owned()
}

pub(crate) fn set_binding(control_key: &str, vk: Option<u8>) -> Result<PathBuf, String> {
    let aliases = CONTROLS
        .iter()
        .find(|m| m.key.eq_ignore_ascii_case(control_key))
        .map_or(&[][..], |m| m.aliases);
    let val = vk.map_or_else(|| "none".to_owned(), vk_name);
    mutate_key(control_key, aliases, &val)
}

pub(crate) fn reset_defaults() -> Result<PathBuf, String> {
    save_edit(|_| Ok(modern_default_bindings()))
}

/// The cursor is hidden: mouse and keyboard on, F10 closed, not unlocked via F6,
/// and the cursor held at the window's centre for the look.
pub(crate) fn hides_cursor() -> bool {
    enabled()
        && !MENU_OPEN.load(Relaxed)
        && !USER_UNLOCKED.load(Relaxed)
        && (crate::mouselook::captured() || mouse().centered)
}

#[derive(Default)]
struct Mouse {
    window: usize,
    velocity: [f32; 2],
    stick: [f32; 2],
    /// Positional 360-degree virtual stick for Weapon Wheel (`Tab`), `Alt`
    /// (`RightStickMouse`), and locked-camera minigames (hotwiring/lockpicking):
    /// stays rock-steady at its exact angle when the mouse stops moving.
    pos_stick: [f32; 2],
    /// 0 = inactive, 1 = radial wheel, 2 = Alt right-stick, 3 = locked-camera minigame.
    pos_mode: u8,
    /// Last instant a keyboard Right-Stick key (`I/J/K/L`) was held (1.5 s grace
    /// window in vehicles so alternating `WASD` + `IJKL` keeps `W`/`S` on Left Stick).
    last_look_key: Option<Instant>,
    last: Option<Instant>,
    last_motion: Option<Instant>,
    centered: bool,
}

fn mouse() -> MutexGuard<'static, Mouse> {
    static STATE: OnceLock<Mutex<Mouse>> = OnceLock::new();
    STATE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// The cursor's displacement from the client area's centre, and the cursor
/// put back there; `None` without the focus, or with the cursor outside
/// the client area before the look has it.
fn recenter(hwnd: HWND, centered: bool) -> Option<[i32; 2]> {
    let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let mut cursor = POINT { x: 0, y: 0 };
    // SAFETY: plain Win32 queries on a window of this process.
    unsafe {
        if wm::GetClientRect(hwnd, &mut rect) == 0 || rect.right <= 0 || rect.bottom <= 0 {
            return None;
        }
        let mut top_left = POINT { x: 0, y: 0 };
        let mut bottom_right = POINT { x: rect.right, y: rect.bottom };
        if windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut top_left) == 0
            || windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut bottom_right) == 0
            || wm::GetCursorPos(&mut cursor) == 0
            || wm::GetForegroundWindow() != hwnd
        {
            return None;
        }
        // Not pulled from the title bar or outside before the look has it.
        if !centered
            && (cursor.x < top_left.x || cursor.x >= bottom_right.x || cursor.y < top_left.y || cursor.y >= bottom_right.y)
        {
            return None;
        }
        let center = POINT {
            x: top_left.x + (bottom_right.x - top_left.x) / 2,
            y: top_left.y + (bottom_right.y - top_left.y) / 2,
        };
        let delta = [cursor.x - center.x, cursor.y - center.y];
        if delta != [0, 0] && wm::SetCursorPos(center.x, center.y) == 0 {
            return None;
        }
        Some(delta)
    }
}

impl Mouse {
    fn update_look(&mut self, delta: [i32; 2], now: Instant, elapsed: Duration, sensitivity: f32) {
        if delta != [0, 0] {
            self.last_motion = Some(now);
            crate::vehicle::note_mouse_motion();
        }
        if self.last_motion.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(40)) {
            self.velocity = [0.0; 2];
            self.stick = [0.0; 2];
            return;
        }
        let seconds = elapsed.as_secs_f32().max(0.001);
        let weight = 1.0 - (-seconds / 0.020).exp();
        // Velocity filtered before it is limited: clamping bursts first
        // loses motion at low frame rates.
        for (v, d) in self.velocity.iter_mut().zip([delta[0] as f32, -(delta[1] as f32)]) {
            let target = d * sensitivity * 0.008 / seconds;
            *v += weight * (target - *v);
        }
        let length = self.velocity[0].hypot(self.velocity[1]);
        if length <= 0.001 {
            self.stick = [0.0; 2];
        } else {
            // Small movements past the controller's dead zone, direction kept.
            let gain = (0.24 + 0.76 * length.min(1.0)) / length;
            self.stick = self.velocity.map(|v| v * gain);
        }
    }

    /// Positional 360-degree virtual thumbstick: integrates mouse counts inside the
    /// unit circle and holds exact angle & deflection steady when the mouse stops.
    fn update_positional_stick(&mut self, delta: [i32; 2], sensitivity: f32) {
        let scale = sensitivity * 0.06;
        let mut x = self.pos_stick[0] + (delta[0] as f32) * scale;
        let mut y = self.pos_stick[1] - (delta[1] as f32) * scale;
        let r = x.hypot(y);
        if r > 1.0 {
            x /= r;
            y /= r;
        }
        self.pos_stick = [x, y];
        self.stick = [x, y];
    }
}

fn normalize_unit_circle(x: f32, y: f32) -> (f32, f32) {
    let len = x.hypot(y);
    if len > 1.0 { (x / len, y / len) } else { (x, y) }
}

/// A repair/shop menu takes keyboard pad bindings even with MenuMouse off.
/// Mouse cursor routing continues to use the player's MenuMouse setting.
fn pad_ui_mode(ui: UiMode, title_screen: Option<&str>) -> UiMode {
    if ui == UiMode::None && title_screen == Some("shop_menu") { UiMode::Menu } else { ui }
}

fn route_phone_cancel(
    b: &Bindings,
    keys: &[KeyState],
    phone_visible: impl FnOnce() -> bool,
    buttons: &mut u32,
) -> Option<Vec<KeyState>> {
    let is_ctrl = |key| matches!(key, 0x11 | 0xA2 | 0xA3);
    if !key_held(keys, 0x11)
        || !b.buttons.iter().any(|&(key, bit)| bit == B && is_ctrl(key) && key_held(keys, key))
        || !phone_visible()
    {
        return None;
    }
    *buttons |= B;
    Some(keys.iter().copied().filter(|key| !is_ctrl(key.virtual_key)).collect())
}

fn apply_lmb_melee(enabled: bool, on_foot: bool, wheel: bool, held: bool, unarmed: Option<bool>, buttons: &mut u32) {
    if enabled && on_foot && !wheel && held && unarmed == Some(true) {
        *buttons |= X;
    }
}

/// Evaluates the virtual gamepad state for the current seat, UI mode, and held keys.
#[allow(clippy::too_many_arguments)]
fn eval_pad(
    b: &Bindings,
    held: impl Fn(u8) -> bool,
    keys: &[KeyState],
    seat: Seat,
    cinematic: bool,
    radial_wheel: bool,
    ui: UiMode,
    ui_pad: PadState,
    sprint_buttons: u32,
    mouse_stick: [f32; 2],
) -> PadState {
    let in_world = ui == UiMode::None;
    // Holding D-Pad Down opens GTA VI's Quick Navigation / Camera overlay
    // (`CINEMATIC [Esc]`, `MARKERS [Tab][Q]`, `CAMERA 1/2/3 [Space]`); yield
    // Space handbrake and aircraft yaw/shoot overrides so overlay buttons work
    // natively in cars and aircraft while keeping W/S/A/D driving intact.
    let quick_nav_held = in_world
        && b.buttons
            .iter()
            .any(|&(vk, bit)| bit == DOWN && vk != 0 && held(vk));
    let driving = in_world && matches!(seat, Seat::Driver | Seat::BoatDriver);
    let duck_active = driving && !cinematic && !radial_wheel && !quick_nav_held;
    let duck_held = duck_active && b.vehicle_duck.iter().copied().any(&held);
    // Modern PC uses Space=A on foot. Keep the existing vehicle-context X
    // prompts (boat jump and Quick Navigation), and original Larp's B Auto
    // Drive shortcut in cinematic cameras, without rewriting native customs.
    let legacy_vehicle = in_world && b.legacy.profile.is_some() && b.handbrake != 0;
    let context_x = legacy_vehicle
        && !(duck_active && b.vehicle_duck.contains(&b.handbrake))
        && ((seat == Seat::BoatDriver && !cinematic)
            || (quick_nav_held && matches!(seat, Seat::Driver | Seat::BoatDriver | Seat::AircraftPilot)));
    let cinematic_handbrake = legacy_vehicle && driving && cinematic && !quick_nav_held;
    let handbrake_active =
        in_world && seat == Seat::Driver && !cinematic && !quick_nav_held && b.handbrake != 0
            && !(duck_active && b.vehicle_duck.contains(&b.handbrake));
    let piloting = in_world && seat == Seat::AircraftPilot && !quick_nav_held;
    let legacy_flight =
        piloting && b.legacy.profile.is_some() && b.legacy.flight.iter().any(Option::is_some);
    let yaw_left_vk = if piloting { b.aircraft_yaw_left } else { 0 };
    let yaw_right_vk = if piloting { b.aircraft_yaw_right } else { 0 };
    let yaw_stole_rb = piloting
        && b.buttons.iter().any(|&(vk, bit)| {
            bit == RIGHT_SHOULDER && vk != 0 && (vk == yaw_left_vk || vk == yaw_right_vk)
        });
    let space_is_only_x = b.buttons.iter().any(|&(vk, bit)| vk == 0x20 && bit == X)
        && !b.buttons.iter().any(|&(vk, bit)| vk == 0x20 && bit != X);
    let shoot_fallback_vk =
        if yaw_stole_rb && space_is_only_x && yaw_left_vk != 0x20 && yaw_right_vk != 0x20 {
            0x20
        } else {
            0
        };
    let lean_key = |vk: u8| matches!(vk, 0x10 | 0x11 | 0xA0..=0xA3);
    // A repair shop can keep the player in the driver's seat while a script
    // camera shows its menu. Those keys must reach their advertised pad binding
    // (e.g. B = Ctrl, Backspace) instead of being claimed by vehicle lean.
    let lean_active = driving && !cinematic;
    let ctrl_cancels = cinematic
        && b.buttons
            .iter()
            .any(|&(vk, bit)| bit == B && matches!(vk, 0x11 | 0xA2 | 0xA3) && held(vk));
    // While aiming on foot with `NativeActions = 1`, suppress the `SwitchShoulder` key
    // (default `X`) from pressing Xbox pad buttons (e.g. `X = Space, X`) so it only fires
    // native `INPUT_SWITCH_SHOULDER` without jumping/rolling/reloading.
    let aiming_on_foot = in_world
        && seat == Seat::None
        && !radial_wheel
        && b.axes[0].iter().copied().any(&held);
    let suppress_shoulder_vk = if aiming_on_foot
        && b.native_actions.enabled
        && b.native_actions.switch_shoulder != 0
    {
        b.native_actions.switch_shoulder
    } else {
        0
    };

    let flight_claims = |vk: u8| {
        legacy_flight
            && (b
                .legacy
                .flight
                .iter()
                .flatten()
                .any(|keys| keys.contains(&vk))
                || vk == yaw_left_vk
                || vk == yaw_right_vk)
    };
    let extra_vehicle_claims = |vk: u8| {
        driving
            && !radial_wheel
            && (b.legacy.horn.contains(&vk) || b.legacy.radio_wheel.contains(&vk)
                || (duck_active && b.vehicle_duck.contains(&vk)))
    };

    let mut buttons = b
        .buttons
        .iter()
        .filter(|&&(vk, bit)| {
            !(lean_active && lean_key(vk) && bit != LEFT_STICK)
                && !((handbrake_active || context_x || cinematic_handbrake) && vk == b.handbrake)
                && !(yaw_left_vk != 0 && vk == yaw_left_vk)
                && !(yaw_right_vk != 0 && vk == yaw_right_vk)
                && !(shoot_fallback_vk != 0 && vk == shoot_fallback_vk)
                && !(suppress_shoulder_vk != 0 && vk == suppress_shoulder_vk)
                && !flight_claims(vk)
                && !extra_vehicle_claims(vk)
                && held(vk)
        })
        .fold(ui_pad.buttons, |v, &(_, bit)| v | bit)
        | sprint_buttons;

    if handbrake_active && held(b.handbrake) {
        buttons |= A;
    }
    if context_x && held(b.handbrake) {
        buttons |= X;
    }
    if cinematic_handbrake && held(b.handbrake) {
        buttons |= B;
    }
    if duck_held {
        buttons |= B;
    }
    if yaw_left_vk != 0 && held(yaw_left_vk) {
        buttons |= X;
    }
    if yaw_right_vk != 0 && held(yaw_right_vk) {
        buttons |= B;
    }
    if shoot_fallback_vk != 0 && held(shoot_fallback_vk) {
        buttons |= RIGHT_SHOULDER;
    }
    if in_world && b.focus.iter().copied().any(&held) {
        buttons |= LEFT_STICK | RIGHT_STICK;
    }
    if driving && !radial_wheel {
        if b.legacy.horn.iter().copied().any(&held) {
            buttons |= LEFT_STICK;
        }
        if b.legacy.radio_wheel.iter().copied().any(&held) {
            buttons |= LEFT;
        }
    }

    let axis_any = |vks: &[u8], skip_vk: &[u8]| -> f32 {
        u8::from(vks.iter().copied().any(|vk| {
            !skip_vk.contains(&vk) && !flight_claims(vk) && !extra_vehicle_claims(vk) && held(vk)
        })) as f32
    };
    let yaw_skip = [yaw_left_vk, yaw_right_vk];
    let lt_base = axis_any(&b.axes[0], if piloting { &yaw_skip } else { &[] });
    let rt_base = axis_any(&b.axes[1], if piloting { &yaw_skip } else { &[] });
    let move_left = axis_any(&b.axes[2], &[]);
    let move_right = axis_any(&b.axes[3], &[]);
    let move_down = axis_any(&b.axes[4], &[]);
    let move_up = axis_any(&b.axes[5], &[]);
    let look_left = axis_any(&b.axes[6], &[]);
    let look_right = axis_any(&b.axes[7], &[]);
    let look_down = axis_any(&b.axes[8], &[]);
    let look_up = axis_any(&b.axes[9], &[]);

    let mut left_trigger = lt_base.max(ui_pad.left_trigger);
    let mut right_trigger = rt_base.max(ui_pad.right_trigger);
    let mut left_y = move_up - move_down;

    if driving {
        // W / S are gas / brake, Shift / Ctrl lean (left stick Y), and Handbrake
        // sends A (land vehicles only). In normal driving, LMB fires RB without
        // RMB braking or strobing LB; in Cinematic Camera, RMB / LMB stay LT / RT
        // so `SPEED 1 / 2 / 3 [RMB] [LMB]` prompts work alongside W / S.
        if cinematic {
            left_trigger = left_trigger.max(move_down);
            right_trigger = right_trigger.max(move_up);
        } else {
            let lt_kb = axis_any(&b.axes[0], &[2]);
            let rt_kb = axis_any(&b.axes[1], &[1]);
            left_trigger = lt_kb.max(move_down).max(ui_pad.left_trigger);
            right_trigger = rt_kb.max(move_up).max(ui_pad.right_trigger);
            if !radial_wheel && held(1) {
                buttons |= RIGHT_SHOULDER;
            }
        }
        let duck_modifier = |generic, left, right| duck_held && b.vehicle_duck.iter().copied()
            .any(|key| [generic, left, right].contains(&key) && held(key));
        let lean_fwd = u8::from(!duck_modifier(0x10, 0xA0, 0xA1) && key_held(keys, 0x10)) as f32;
        let lean_back = u8::from(!ctrl_cancels && !duck_modifier(0x11, 0xA2, 0xA3) && key_held(keys, 0x11)) as f32;
        let lean = lean_fwd - lean_back;
        // In Cinematic / scripted vehicle cameras, let W/S also drive left_y when
        // Shift/Ctrl are not held so scripted vehicle minigames keep W/S on Left Stick.
        left_y = if cinematic && lean == 0.0 {
            move_up - move_down
        } else {
            lean
        };
    }

    let mut left_x = move_right - move_left;
    if legacy_flight {
        let flight = |index: usize| {
            b.legacy.flight[index]
                .as_ref()
                .map_or(0.0, |keys| u8::from(keys.iter().copied().any(&held)) as f32)
        };
        left_x += flight(5) - flight(4);
        left_y += flight(2) - flight(3);
        right_trigger = right_trigger.max(flight(0));
        left_trigger = left_trigger.max(flight(1));
        if flight(6) != 0.0 {
            buttons |= RIGHT_SHOULDER;
        }
        if flight(7) != 0.0 {
            buttons |= LEFT_STICK;
        }
    }
    let (mut left_x, mut left_y) = normalize_unit_circle(left_x, left_y);
    if in_world && seat == Seat::None && b.legacy.walk.iter().copied().any(&held) {
        let scale = b.legacy.walk_scale.unwrap_or(0.4);
        left_x *= scale;
        left_y *= scale;
    }
    let (look_x, look_y) = normalize_unit_circle(look_right - look_left, look_up - look_down);
    PadState {
        buttons,
        left_trigger,
        right_trigger,
        left_x,
        left_y,
        // Keyboard look keys override the mouse while held; normalized to unit circle.
        right_x: if look_x != 0.0 || look_y != 0.0 { look_x } else { mouse_stick[0] },
        right_y: if look_x != 0.0 || look_y != 0.0 { look_y } else { mouse_stick[1] },
    }
}

fn positional_mode(wheel: bool, manual: bool, locked: bool, radio: bool) -> u8 {
    if wheel && !radio {
        1
    } else if manual {
        2
    } else if locked && !radio {
        3
    } else {
        0
    }
}

/// The pad mouse and keyboard make now, `keys` the keyboard's held keys as
/// the poll has them; `None` while off.
pub(super) fn sample(keys: &[KeyState]) -> Option<PadState> {
    let b = load_bindings()?;
    let b = b.as_ref();
    let mut m = mouse();
    // SAFETY: plain Win32 queries.
    let hwnd = unsafe { wm::GetForegroundWindow() };
    let mut pid = 0;
    unsafe { wm::GetWindowThreadProcessId(hwnd, &mut pid) };
    if MENU_OPEN.load(Relaxed) || hwnd.is_null() || pid != std::process::id() {
        crate::mouselook::set_captured(hwnd, false);
        crate::mouselook::set_right_stick_override(false);
        crate::mouselook::set_stick_routed(false);
        *m = Mouse::default();
        *wheel() = Wheel::default();
        crate::native_actions::clear_wheel();
        return Some(PadState::default());
    }
    if m.window != hwnd as usize {
        *m = Mouse { window: hwnd as usize, ..Default::default() };
    }
    // The mouse buttons held now, a bit per virtual key.
    // SAFETY: plain Win32 queries.
    let physical = [1u8, 2, 4, 5, 6]
        .into_iter()
        .filter(|vk| unsafe { GetAsyncKeyState((*vk).into()) } < 0)
        .fold(0u32, |v, vk| v | 1 << vk);
    // On the title's menus and map the mouse is theirs (`menumouse`): its
    // buttons and wheel are not the bindings'. Back in the world, a button
    // still held from a menu's click does nothing until let go.
    let ui = crate::mouselook::ui_mode();
    let title_screen = crate::mouselook::menu_or_paused();
    let pad_ui = pad_ui_mode(ui, title_screen);
    let was_ui = UI_WAS_ON.swap(ui != UiMode::None, Relaxed);
    if ui != UiMode::None && !was_ui {
        forget_buttons();
        *wheel() = Wheel::default();
        crate::native_actions::clear_wheel();
    } else if ui == UiMode::None && was_ui {
        SWALLOWED.store(physical, Relaxed);
        forget_buttons();
    }
    // A button pressed while the title is held for its pipelines does
    // nothing until let go, so one held as the hold ends presses nothing.
    if larp_gpu::pipeline::holding_input() {
        SWALLOWED.fetch_or(physical, Relaxed);
        forget_buttons();
    }
    // A focus click let go where the window missed its button-up.
    FOCUS_CLICK.fetch_and(physical, Relaxed);
    SWALLOWED.fetch_and(physical, Relaxed);
    let swallowed = ignored_buttons() & physical;
    let mut ui_pad = super::menumouse::pad(ui, physical);
    let remaining_keys = if pad_ui == UiMode::None
        && !FORCE_ON_FOOT_MODE.load(Relaxed)
        && crate::vehicle::keyboard_driving()
        && matches!(crate::vehicle::seat(), Seat::Driver | Seat::BoatDriver)
    {
        route_phone_cancel(b, keys, crate::mouselook::phone_visible, &mut ui_pad.buttons)
    } else {
        None
    };
    let keys = remaining_keys.as_deref().unwrap_or(keys);
    let now = Instant::now();
    static START: OnceLock<Instant> = OnceLock::new();
    let ms = now.duration_since(*START.get_or_init(|| now)).as_millis() as u64;
    let wheel_key = wheel().poll(ms);
    let held = |vk: u8| match vk {
        _ if ui != UiMode::None && (is_mouse_button(vk) || vk == WHEEL_UP || vk == WHEEL_DOWN) => false,
        WHEEL_UP | WHEEL_DOWN => wheel_key == Some(vk),
        _ if is_mouse_button(vk) => swallowed & (1 << vk) == 0 && (latched(vk) || physical & (1 << vk) != 0),
        _ => key_held(keys, vk),
    };
    // The optional old ADS multiplier follows the actual rebound aim key. The
    // base value stays in bindings.ini, so releasing aim restores it and live
    // sensitivity edits continue to work.
    let ads = b.legacy.ads_sensitivity.unwrap_or(1.0);
    let aiming = ui == UiMode::None && b.axes[0].iter().copied().any(&held);
    let ads_factor = if aiming { ads } else { 1.0 };
    if ads != 1.0 && crate::mouselook::installed() {
        crate::mouselook::set_sensitivity(b.aim.sensitivity.unwrap_or(0.0015) * ads_factor);
    }

    // Hold `RightStickMouse` (default Alt) under `NativeAim = 1` to temporarily
    // pause 1:1 camera look and steer the 360-degree Right Stick with the mouse
    // (carjacking, lockpicking, fishing; ignores Alt+Enter / Alt+Tab).
    let unlocked = USER_UNLOCKED.load(Relaxed);
    let rs_mouse_held = ui == UiMode::None
        && !unlocked
        && b.right_stick_mouse != 0
        && held(b.right_stick_mouse)
        && !key_held(keys, 0x0D)
        && !key_held(keys, 0x09);
    let left_drag =
        ui == UiMode::None && !unlocked && b.legacy.left_stick_drag.iter().copied().any(&held);
    let right_drag =
        ui == UiMode::None && !unlocked && b.legacy.right_stick_drag.iter().copied().any(&held);
    let flight_mouse = ui == UiMode::None
        && !unlocked
        && b.legacy.flight_mouse
        && !FORCE_ON_FOOT_MODE.load(Relaxed)
        && crate::vehicle::seat() == Seat::AircraftPilot;

    // The title's look takes the mouse 1:1 in the world; on its menus (or when
    // unlocked with F6) the cursor is free. On the weapon wheel (`Tab`), while
    // holding `RightStickMouse` (`Alt`), or during a locked-camera minigame
    // (hotwiring / lockpicking / fishing), the mouse drives a positional 360°
    // virtual right stick that holds its exact angle steady when you stop moving.
    let native_eligible = crate::mouselook::installed()
        && crate::mouselook::menu_or_paused().is_none()
        && !unlocked;
    crate::mouselook::set_captured(hwnd, native_eligible);
    let radial_wheel = crate::mouselook::radial_wheel_active();
    let rs_mouse = native_eligible && rs_mouse_held;
    crate::mouselook::set_right_stick_override(rs_mouse || left_drag || right_drag || flight_mouse);
    let true_cinematic = crate::vehicle::is_true_cinematic_camera_active();
    // Share the seat lookup with driving below. Most contexts need no extra query.
    let current_seat = std::cell::LazyCell::new(crate::vehicle::seat);
    let context = crate::native_actions::right_stick_context(|| *current_seat);
    let native_minigame =
        ui == UiMode::None && !unlocked && !radial_wheel && context == StickContext::Minigame;
    let camera_locked = native_minigame
        || (context == StickContext::Idle
            && native_eligible
            && !radial_wheel
            && !true_cinematic
            && crate::mouselook::camera_locked_for_minigame());
    let pos_mode: u8 = if left_drag || flight_mouse {
        4
    } else if right_drag {
        5
    } else {
        positional_mode(
            radial_wheel && (native_eligible || (!crate::mouselook::installed() && !unlocked && ui == UiMode::None)),
            rs_mouse || (!crate::mouselook::installed() && !unlocked && rs_mouse_held),
            camera_locked,
            context == StickContext::Radio,
        )
    };
    let positional_stick = pos_mode != 0;
    crate::mouselook::set_stick_routed(native_eligible && positional_stick);
    let native = native_eligible && !positional_stick;
    let elapsed = m.last.map_or(Duration::from_millis(8), |last| now.duration_since(last));
    if native {
        m.velocity = [0.0; 2];
        m.stick = [0.0; 2];
        m.pos_stick = [0.0; 2];
        m.pos_mode = 0;
        m.centered = false;
        m.last = Some(now);
    } else if positional_stick {
        if m.pos_mode != pos_mode {
            m.pos_stick = [0.0; 2];
            m.stick = [0.0; 2];
            m.pos_mode = pos_mode;
            if crate::mouselook::installed() {
                let _ = crate::mouselook::take_stick_delta();
            }
        }
        let delta = if crate::mouselook::installed() {
            crate::mouselook::take_stick_delta()
        } else if elapsed >= Duration::from_millis(8) {
            let displacement = recenter(hwnd, m.centered);
            let d = if m.centered { displacement.unwrap_or_default() } else { [0, 0] };
            m.centered = displacement.is_some();
            m.last = Some(now);
            d
        } else {
            [0, 0]
        };
        let sensitivity = if matches!(pos_mode, 4 | 5) {
            1.0 / (b.legacy.stick_drag_range.unwrap_or(400.0) * 0.06)
        } else {
            b.sensitivity
        };
        m.update_positional_stick(delta, sensitivity);
    } else if unlocked || (crate::mouselook::installed() && !crate::mouselook::captured()) {
        // A menu or F6 unlock: the cursor is the title's and the player's, not the look's.
        *m = Mouse { window: hwnd as usize, last_look_key: m.last_look_key, ..Default::default() };
    } else if elapsed >= Duration::from_millis(8) {
        m.pos_stick = [0.0; 2];
        m.pos_mode = 0;
        let displacement = recenter(hwnd, m.centered);
        let delta = if m.centered { displacement.unwrap_or_default() } else { [0, 0] };
        m.centered = displacement.is_some();
        m.update_look(delta, now, elapsed, b.sensitivity * ads_factor);
        m.last = Some(now);
    }

    // In vehicles, yield driving remaps back to pure 360° WASD Left Stick while
    // actively in a two-stick minigame (holding Alt, using I/J/K/L within 1.5 s,
    // or when the gameplay camera is locked outside Cinematic/scripted driving —
    // scripted/cinematic vehicle cameras already pass W/S to left_y in eval_pad).
    let look_keys_held = ui == UiMode::None
        && b.axes[6..10].iter().any(|vks| vks.iter().copied().any(&held));
    if look_keys_held {
        m.last_look_key = Some(now);
    }
    let look_keys_recent = look_keys_held
        || m.last_look_key
            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(1500));
    let any_cinematic = crate::vehicle::is_cinematic_camera_active();
    let minigame_override =
        rs_mouse_held || look_keys_recent || native_minigame || (camera_locked && !any_cinematic);

    let seat = if pad_ui == UiMode::None
        && !FORCE_ON_FOOT_MODE.load(Relaxed)
        && !minigame_override
        && (crate::vehicle::keyboard_driving() || b.legacy.flight.iter().any(Option::is_some))
    {
        let current = *current_seat;
        if crate::vehicle::keyboard_driving() || current == Seat::AircraftPilot {
            current
        } else {
            Seat::None
        }
    } else {
        Seat::None
    };
    let driving = matches!(seat, Seat::Driver | Seat::BoatDriver);
    let cinematic = driving && crate::vehicle::is_cinematic_camera_active();
    let moving = b.axes[2..6].iter().any(|vks| vks.iter().copied().any(&held));
    let sprint_wanted = pad_ui == UiMode::None && !driving && moving && b.sprint.iter().copied().any(&held);
    let sprint_buttons = lock_sprint().step(sprint_wanted, now, b.sprint_mode);

    let mut pad = eval_pad(
        b,
        held,
        keys,
        seat,
        cinematic,
        radial_wheel,
        pad_ui,
        ui_pad,
        sprint_buttons,
        if matches!(pos_mode, 4 | 5) {
            [0.0; 2]
        } else {
            m.stick
        },
    );
    if pos_mode == 4 {
        pad.left_x = m.stick[0];
        pad.left_y = m.stick[1];
    }
    if pos_mode == 5 {
        pad.right_x = m.stick[0];
        pad.right_y = m.stick[1];
    }
    if b.legacy.lmb_melee {
        let on_foot = pad_ui == UiMode::None && title_screen.is_none() && !unlocked
            && crate::vehicle::seat() == Seat::None;
        let unarmed = if on_foot && !radial_wheel && held(1) { crate::vehicle::is_unarmed() } else { None };
        apply_lmb_melee(true, on_foot, radial_wheel, held(1), unarmed, &mut pad.buttons);
    }
    Some(pad)
}


/// Whether `vk` is held in `keys`. The poll reports Shift, Ctrl and Alt by
/// side only (`0xA0`..=`0xA5`, as devices do), so their generic keys
/// (`0x10`..=`0x12`, the names Shift, Ctrl and Alt) are either side's.
fn key_held(keys: &[KeyState], vk: u8) -> bool {
    let sides = match vk {
        0x10 => [0xA0, 0xA1],
        0x11 => [0xA2, 0xA3],
        0x12 => [0xA4, 0xA5],
        _ => [vk, vk],
    };
    keys.iter().any(|k| sides.contains(&k.virtual_key))
}

/// A sprint click starts this long after the player starts moving (the
/// stick already pushed when the game sees it in), and holds this long.
const SPRINT_DELAY: Duration = Duration::from_millis(60);
const SPRINT_CLICK: Duration = Duration::from_millis(120);
/// `tap`: A pressed this long, then let go this long, over and over.
const SPRINT_TAP_ON: Duration = Duration::from_millis(70);
const SPRINT_TAP_OFF: Duration = Duration::from_millis(90);

/// How the optional dedicated `Sprint` key behaves while moving (`SprintMode` in bindings.ini).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SprintMode {
    /// A tapped over and over while moving (GTA Standard layout full sprint).
    #[default]
    TapA,
    /// A held while moving (GTA Standard layout jog / Hold-to-Sprint).
    HoldA,
    /// Left stick clicked once as the player starts moving (Standard FPS preset; crouches on default layout).
    Click,
    /// Left stick held in while moving (Standard FPS preset).
    HoldLs,
}

impl SprintMode {
    pub(crate) const ALL: [Self; 4] = [Self::TapA, Self::HoldA, Self::Click, Self::HoldLs];

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Click => "click",
            Self::HoldLs => "hold",
            Self::TapA => "tap",
            Self::HoldA => "holda",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "click" => Self::Click,
            "hold" | "holdls" => Self::HoldLs,
            "tap" | "tapa" => Self::TapA,
            "holda" => Self::HoldA,
            _ => return None,
        })
    }
}

/// Sprint as the pad does it, while the player moves with a sprint key held
/// (never standing still, where the stick's click is another action).
#[derive(Default)]
struct Sprint {
    /// Since when sprint has been wanted.
    since: Option<Instant>,
}

impl Sprint {
    /// The pad buttons sprint presses now.
    fn step(&mut self, wanted: bool, now: Instant, mode: SprintMode) -> u32 {
        if !wanted {
            self.since = None;
            return 0;
        }
        let since = *self.since.get_or_insert(now);
        let t = now.duration_since(since);
        match mode {
            SprintMode::Click => {
                if t >= SPRINT_DELAY && t < SPRINT_DELAY + SPRINT_CLICK {
                    LEFT_STICK
                } else {
                    0
                }
            }
            SprintMode::HoldLs => LEFT_STICK,
            SprintMode::HoldA => A,
            SprintMode::TapA => {
                let period = (SPRINT_TAP_ON + SPRINT_TAP_OFF).as_micros();
                if t.as_micros() % period < SPRINT_TAP_ON.as_micros() { A } else { 0 }
            }
        }
    }
}

fn lock_sprint() -> MutexGuard<'static, Sprint> {
    static SPRINT: OnceLock<Mutex<Sprint>> = OnceLock::new();
    SPRINT.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// The mouse was the menus' at the last poll.
static UI_WAS_ON: AtomicBool = AtomicBool::new(false);
/// Mouse buttons held since a menu let the mouse go: ignored until let go.
static SWALLOWED: AtomicU32 = AtomicU32::new(0);
/// Mask the activating button before focus changes. The poll thread can
/// see it via GetAsyncKeyState before the window receives its button-down.
static ACTIVATING: AtomicU32 = AtomicU32::new(0);
/// The buttons whose press brought the window to the front, a bit per
/// virtual key: ignored until their button-up message.
static FOCUS_CLICK: AtomicU32 = AtomicU32::new(0);

/// The mouse buttons the bindings ignore now, a bit per virtual key.
fn ignored_buttons() -> u32 {
    SWALLOWED.load(Relaxed) | ACTIVATING.load(Acquire) | FOCUS_CLICK.load(Relaxed)
}

/// Whether this message belongs to a click that only brought the window to
/// the front: neither the title's menus (where a click is A) nor the
/// bindings see it, so tabbing back in with the mouse presses nothing. The
/// window still gets the message. Only a click in the client area counts
/// (`WM_MOUSEACTIVATE`'s hit test): one on the frame of a framed window
/// goes to the frame, and the next click inside is a click.
fn focus_click(message: u32, wparam: usize, lparam: isize) -> bool {
    match message {
        wm::WM_MOUSEACTIVATE => {
            let down = ((lparam >> 16) & 0xffff) as u32;
            let mask = if (lparam & 0xffff) as u32 != wm::HTCLIENT {
                0
            } else if down == wm::WM_XBUTTONDOWN {
                // Only the subsequent button message tells us which X button.
                (1 << 5) | (1 << 6)
            } else if let Some((vk, true)) = button_message(down, 0) {
                1 << vk
            } else {
                0
            };
            ACTIVATING.store(mask, Release);
            false
        }
        wm::WM_KILLFOCUS => {
            ACTIVATING.store(0, Relaxed);
            FOCUS_CLICK.store(0, Relaxed);
            false
        }
        _ => match button_message(message, wparam) {
            Some((vk, true)) => {
                let activating = ACTIVATING.load(Relaxed) & (1 << vk) != 0;
                if activating {
                    FOCUS_CLICK.fetch_or(1 << vk, Relaxed);
                }
                ACTIVATING.store(0, Release);
                activating
            }
            Some((vk, false)) => {
                ACTIVATING.fetch_and(!(1 << vk), Relaxed);
                FOCUS_CLICK.fetch_and(!(1 << vk), Relaxed) & (1 << vk) != 0
            }
            _ => false,
        },
    }
}

static PAD_CURSOR_HIDDEN: AtomicBool = AtomicBool::new(false);

fn pad_cursor_hidden(was_hidden: bool, pad: bool, keyboard: bool, free: bool) -> bool {
    !free && !keyboard && (pad || was_hidden)
}

/// Refresh a stationary cursor on its owning window thread when the device changes.
pub(super) fn update_pad_cursor(pad: bool, keyboard: bool) {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var("LARP_HIDE_PAD_CURSOR").is_ok_and(|s| flag(&s) == Some(true))) {
        return;
    }
    // A held stick must not take the pointer back immediately after mouse movement.
    static PAD_HELD: AtomicBool = AtomicBool::new(false);
    let pressed = !PAD_HELD.swap(pad, Relaxed) && pad;
    let was = PAD_CURSOR_HIDDEN.load(Relaxed);
    let hide = pad_cursor_hidden(was, pressed, keyboard, menu_open() || user_unlocked());
    if hide == was {
        return;
    }
    // SAFETY: only post a cursor refresh to our own foreground client area.
    unsafe {
        let hwnd = wm::GetForegroundWindow();
        let mut pid = 0;
        wm::GetWindowThreadProcessId(hwnd, &mut pid);
        let mut point = POINT::default();
        let mut rect = RECT::default();
        if pid != std::process::id()
            || wm::GetCursorPos(&mut point) == 0
            || wm::WindowFromPoint(point) != hwnd
            || windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut point) == 0
            || wm::GetClientRect(hwnd, &mut rect) == 0
            || point.x < 0
            || point.y < 0
            || point.x >= rect.right
            || point.y >= rect.bottom
        {
            PAD_CURSOR_HIDDEN.store(false, Relaxed);
            return;
        }
        PAD_CURSOR_HIDDEN.store(hide, Relaxed);
        if wm::PostMessageW(hwnd, wm::WM_SETCURSOR, hwnd as usize, wm::HTCLIENT as isize) == 0 {
            PAD_CURSOR_HIDDEN.store(false, Relaxed);
        }
    }
}

/// The windows' message handler (`larp_gpu::on_window_input`): mouse
/// buttons and the wheel noted, the buttons forgotten with the focus, and
/// the cursor hidden over the client area while the look holds it. Every
/// message but a hidden cursor's goes on to the window as before.
pub(crate) fn window_message(hwnd: *mut std::ffi::c_void, message: u32, wparam: usize, lparam: isize) -> Option<isize> {
    if message == wm::WM_KILLFOCUS {
        PAD_CURSOR_HIDDEN.store(false, Relaxed);
    } else if message == wm::WM_SETCURSOR && PAD_CURSOR_HIDDEN.load(Relaxed) {
        // Mouse-generated WM_SETCURSOR has a mouse message in the high word.
        if lparam == wm::HTCLIENT as isize
            && !menu_open()
            && !user_unlocked()
            // SAFETY: plain Win32 query on the window thread.
            && unsafe { wm::GetForegroundWindow() } == hwnd
        {
            // SAFETY: on the window thread, only over our client area.
            unsafe { wm::SetCursor(std::ptr::null_mut()) };
            return Some(1);
        }
        PAD_CURSOR_HIDDEN.store(false, Relaxed);
    }
    if !enabled() {
        return None;
    }
    if focus_click(message, wparam, lparam) {
        return None;
    }
    // Capture Mouse1..Mouse5 clicks while `F10 -> Controls` is listening for a rebind.
    if REBIND_CAPTURING.load(Acquire) {
        let mvk = match message {
            wm::WM_LBUTTONDOWN => Some(1u8),
            wm::WM_RBUTTONDOWN => Some(2u8),
            wm::WM_MBUTTONDOWN => Some(4u8),
            wm::WM_XBUTTONDOWN => Some(if ((wparam >> 16) & 0xffff) == 2 { 6u8 } else { 5u8 }),
            _ => None,
        };
        if let Some(vk) = mvk {
            REBIND_MOUSE_VK.store(vk, Release);
            return Some(0);
        }
    }
    crate::mouselook::window_message(hwnd, message, lparam);
    if !MENU_OPEN.load(Relaxed)
        && matches!(
            message,
            wm::WM_LBUTTONDOWN
                | wm::WM_RBUTTONDOWN
                | wm::WM_MBUTTONDOWN
                | wm::WM_XBUTTONDOWN
                | wm::WM_MOUSEWHEEL
        )
    {
        super::note_input(super::LastInput::KeyboardMouse);
    }
    // The title's menus and map: the cursor shows and is theirs.
    let ui = crate::mouselook::ui_mode();
    if ui != UiMode::None {
        match message {
            wm::WM_SETCURSOR if (lparam & 0xFFFF) as u32 == wm::HTCLIENT => {
                // SAFETY: plain Win32 calls on the window's thread; a system cursor.
                unsafe { wm::SetCursor(wm::LoadCursorW(std::ptr::null_mut(), wm::IDC_ARROW)) };
                return Some(1);
            }
            wm::WM_KILLFOCUS => forget_buttons(),
            _ => {
                super::menumouse::window_message(ui, hwnd, message, wparam, lparam);
            }
        }
        return None;
    }
    match message {
        wm::WM_KEYDOWN => {
            let is_repeat = (lparam & (1 << 30)) != 0;
            if !is_repeat && !MENU_OPEN.load(Relaxed) {
                match wparam {
                    0x74 /* VK_F5 */ => {
                        let next = !FORCE_ON_FOOT_MODE.fetch_xor(true, std::sync::atomic::Ordering::SeqCst);
                        tracing::info!(active = next, "mouse and keyboard: force on-foot mode toggled (F5)");
                    }
                    0x75 /* VK_F6 */ => {
                        let unlocked = !USER_UNLOCKED.fetch_xor(true, std::sync::atomic::Ordering::SeqCst);
                        if unlocked {
                            crate::mouselook::set_captured(hwnd, false);
                            // Show the arrow immediately without waiting for the next WM_SETCURSOR.
                            // SAFETY: plain Win32 call on the window's thread; a system cursor.
                            unsafe { wm::SetCursor(wm::LoadCursorW(std::ptr::null_mut(), wm::IDC_ARROW)) };
                        }
                        tracing::info!(unlocked, "mouse and keyboard: cursor lock toggled (F6)");
                    }
                    0x77 /* VK_F8 */ if crate::vehicle::auto_center_hook_active() => {
                        let next = crate::vehicle::cycle_auto_center();
                        let _ = set_vehicle_auto_center_mode(next);
                    }
                    0xDB /* '[' */ if crate::mouselook::captured() => {
                        let sens = crate::mouselook::adjust_sensitivity(1.0 / 1.15);
                        let _ = set_aim_sensitivity(sens);
                        tracing::info!(aim_sensitivity = sens, "mouse and keyboard: AimSensitivity decreased ([)");
                    }
                    0xDD /* ']' */ if crate::mouselook::captured() => {
                        let sens = crate::mouselook::adjust_sensitivity(1.15);
                        let _ = set_aim_sensitivity(sens);
                        tracing::info!(aim_sensitivity = sens, "mouse and keyboard: AimSensitivity increased (])");
                    }
                    _ => {}
                }
            }
        }
        wm::WM_MOUSEWHEEL if !larp_gpu::pipeline::holding_input() => {
            wheel_scroll(hwnd, i32::from((wparam >> 16) as u16 as i16));
        }
        wm::WM_KILLFOCUS => {
            forget_buttons();
            crate::mouselook::clear_motion();
            crate::native_actions::clear_wheel();
        }
        wm::WM_SETCURSOR if (lparam & 0xFFFF) as u32 == wm::HTCLIENT && hides_cursor() => {
            // SAFETY: a plain Win32 call on the window's thread.
            unsafe { wm::SetCursor(std::ptr::null_mut()) };
            return Some(1);
        }
        _ => {
            note_button(message, wparam);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ControlsDir(PathBuf);

    impl ControlsDir {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let name = format!("larp-controls-import-{}-{}", std::process::id(), NEXT.fetch_add(1, Relaxed));
            let path = std::env::temp_dir().join(name);
            std::fs::create_dir(&path).expect("create private controls fixture");
            Self(path)
        }
    }

    impl Drop for ControlsDir {
        fn drop(&mut self) {
            let Ok(actual) = self.0.canonicalize() else { return };
            let Ok(temp) = std::env::temp_dir().canonicalize() else { return };
            if actual.parent() == Some(temp.as_path()) && actual.file_name() == self.0.file_name() {
                let _ = std::fs::remove_dir_all(actual);
            }
        }
    }

    #[test]
    fn controller_only_preserves_legacy_icons_without_seeding_native_bindings() {
        let dir = ControlsDir::new();
        let legacy = dir.0.join("controls.ini");
        let native = dir.0.join("bindings.ini");
        std::fs::write(&legacy, "profile=modern\nprompts=playstation\n").unwrap();
        assert_eq!(controller_prompt_file(&native, false, Some(&legacy)), PromptMode::PlayStation);
        assert!(!native.exists());
        std::fs::write(&native, "Enabled=0\nPrompts=xbox\n").unwrap();
        assert_eq!(controller_prompt_file(&native, true, Some(&legacy)), PromptMode::Xbox);
        std::fs::write(&native, [0xff]).unwrap();
        assert_eq!(controller_prompt_file(&native, true, Some(&legacy)), PromptMode::Auto);
        std::fs::remove_file(&native).unwrap();
        let mut utf16 = vec![0xff, 0xfe];
        for ch in "profile=modern\nprompts=xbox\n".encode_utf16() { utf16.extend_from_slice(&ch.to_le_bytes()); }
        std::fs::write(&legacy, &utf16).unwrap();
        assert_eq!(controller_prompt_file(&native, false, Some(&legacy)), PromptMode::Xbox);
        assert_eq!(std::fs::read(&legacy).unwrap(), utf16);
        assert!(!native.exists());
        std::fs::write(&legacy, "profile=modern\nprompts=keys\n").unwrap();
        assert_eq!(controller_prompt_file(&native, false, Some(&legacy)), PromptMode::Auto);
    }

    #[test]
    fn failed_legacy_import_stays_in_memory_and_retries_after_repair() {
        let dir = ControlsDir::new();
        let invalid: &[&[u8]] = &[&[0xff], b"profile=custom\nbroken entry\n", &[0xff, 0xfe, 0]];
        for (index, bytes) in invalid.iter().enumerate() {
            let source = dir.0.join(format!("controls-{index}.ini"));
            let requested = dir.0.join(format!("native-{index}/bindings.ini"));
            let fallback = dir.0.join(format!("fallback-{index}"));
            std::fs::write(&source, bytes).unwrap();
            let mut path = requested.clone();
            let temporary = seed_bindings(&mut path, Some(&source), Some(&fallback));
            assert_eq!(temporary, modern_default_bindings());
            assert_eq!(path, requested);
            assert!(!requested.exists() && !requested.with_extension("ini.new").exists());
            assert!(!fallback.exists(), "failed imports must never create fallback bindings");
            assert_eq!(std::fs::read(&source).unwrap(), *bytes);

            let repaired = "profile=custom\na=J\nx=none\nmove_up=I\nflight_pitch_down=none\n";
            std::fs::write(&source, repaired).unwrap();
            let imported = seed_bindings(&mut path, Some(&source), Some(&fallback));
            let bindings = parse(&imported).unwrap();
            assert_eq!(bindings.legacy.profile.as_deref(), Some("custom"));
            assert!(bindings.buttons.contains(&(b'J', A)));
            assert!(!bindings.buttons.iter().any(|(_, button)| *button == X));
            assert_eq!(bindings.axes[5], [b'I']);
            assert_eq!(bindings.legacy.flight[2], Some(Vec::new()));
            assert_eq!(std::fs::read_to_string(&requested).unwrap(), imported);
            assert_eq!(std::fs::read_to_string(&source).unwrap(), repaired);
        }
        let missing = dir.0.join("missing-controls.ini");
        let mut native = dir.0.join("missing/bindings.ini");
        let fallback = dir.0.join("missing-fallback");
        assert_eq!(seed_bindings(&mut native, Some(&missing), Some(&fallback)), modern_default_bindings());
        assert!(!native.exists() && !fallback.exists());
    }

    #[test]
    fn explicit_native_rebind_can_save_after_failed_legacy_import_and_keeps_priority() {
        let dir = ControlsDir::new();
        let source = dir.0.join("controls.ini");
        std::fs::write(&source, [0xff]).unwrap();
        let mut native = dir.0.join("bindings.ini");
        let temporary = seed_bindings(&mut native, Some(&source), None);
        assert!(!native.exists());
        // The same edit/save operations used by F10 remain an explicit user action.
        let edited = upsert_ini_key(&temporary, "A", &[], "J");
        save_atomic(&native, &edited).unwrap();
        assert_eq!(std::fs::read(&source).unwrap(), [0xff]);
        std::fs::write(&source, "profile=modern\na=K\n").unwrap();
        let (resolved, exists) = resolve_bindings_path(Some(native.clone()), None, None);
        assert!(exists);
        assert_eq!(resolved, native);
        let bindings = parse(&std::fs::read_to_string(resolved).unwrap()).unwrap();
        assert!(bindings.buttons.contains(&(b'J', A)));
        assert!(!bindings.buttons.contains(&(b'K', A)));
    }

    #[test]
    fn only_stable_valid_external_edits_can_replace_bindings() {
        let mut watch = BindingWatch::default();
        let original = "MoveUp = W\n";
        let edited = "MoveUp = Z\n";
        assert_eq!(watch.observe(1, Some(original.into())), None);
        assert_eq!(watch.observe(1, Some(edited.into())), None);
        assert_eq!(watch.observe(1, None), None);
        assert_eq!(watch.observe(1, Some(edited.into())), None);
        assert_eq!(watch.observe(1, Some(edited.into())), Some(edited));
        assert_eq!(watch.observe(1, Some(edited.into())), None);
        assert_eq!(watch.observe(2, Some(edited.into())), None);
        assert_eq!(watch.observe(2, Some(edited.into())), Some(edited));
        for invalid in ["", "# saving", "Unknown = X", "MoveUp = bogus", "AimSensitivity = NaN", "Enabled = 0"] {
            assert!(parse_bindings(invalid, true).is_err(), "{invalid}");
        }
        let recovered = parse_bindings("Unknown = X\nMoveUp = Z\nAimSensitivity = 0.0012\n", true).unwrap();
        assert_eq!(recovered.axes[5], vec![b'Z']);
        assert_eq!(recovered.aim.sensitivity, Some(0.0012));
    }

    // Run in a child so the process-wide store and watcher use a private file.
    #[test]
    fn watch_external_saves() {
        if std::env::var_os("VODKA_TEST_BINDINGS_CHILD").is_none() {
            let path = std::env::temp_dir().join(format!("vodka-bindings-{}.ini", std::process::id()));
            save_atomic(&path, "MoveUp = W\n").unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "modules::gameinput::mnk::tests::watch_external_saves"])
                .env("VODKA_TEST_BINDINGS_CHILD", &path)
                .env("LARP_MNK", "1")
                .env("LARP_MNK_BINDINGS", &path)
                .status()
                .unwrap();
            std::fs::remove_file(path).unwrap();
            assert!(status.success());
            return;
        }
        let path = PathBuf::from(std::env::var_os("VODKA_TEST_BINDINGS_CHILD").unwrap());
        assert_eq!(path, PathBuf::from(std::env::var_os("LARP_MNK_BINDINGS").unwrap()));
        assert_eq!(path.parent(), Some(std::env::temp_dir().as_path()));
        let forward = || load_bindings().unwrap().axes[5].clone();
        assert_eq!(forward(), vec![b'W']);
        std::fs::write(&path, "MoveUp = bogus\n").unwrap();
        std::thread::sleep(Duration::from_millis(800));
        assert_eq!(forward(), vec![b'W']);
        let initial = crate::mouselook::sensitivity();
        assert!(set_aim_sensitivity(0.0014).is_err());
        assert_eq!(crate::mouselook::sensitivity(), initial);
        save_atomic(&path, "MoveUp = Z\nAimSensitivity = 0.0012\n").unwrap();
        let start = Instant::now();
        while forward() != vec![b'Z'] {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(aim_sensitivity(), 0.0012);
        assert_eq!(crate::mouselook::sensitivity(), 0.0012);
        std::fs::write(&path, "MoveUp = S\n").unwrap();
        set_aim_sensitivity(0.0014).unwrap();
        assert_eq!(forward(), vec![b'S']);
        assert!(std::fs::read_to_string(&path).unwrap().contains("MoveUp = S"));
        // Block the atomic save and check that neither the live hook nor the
        // thread-local cache sees the failed edit.
        let temp = path.with_extension("ini.new");
        std::fs::create_dir(&temp).unwrap();
        let result = set_aim_sensitivity(0.002);
        std::fs::remove_dir(temp).unwrap();
        assert!(result.is_err());
        assert_eq!(aim_sensitivity(), 0.0014);
        assert_eq!(crate::mouselook::sensitivity(), 0.0014);
    }

    fn ks(vk: u8) -> KeyState {
        KeyState { virtual_key: vk, ..Default::default() }
    }

    fn stock_bindings() -> Bindings {
        parse(
            "NativeAim = 1\n\
             MoveUp = W\nMoveDown = S\nMoveLeft = A\nMoveRight = D\n\
             Sprint = none\nSprintMode = tap\n\
             RT = Mouse1\nLT = Mouse2\n\
             A = Shift, Enter\nB = R, Backspace\nX = Space, X\nY = F\n\
             LB = Tab\nRB = Q\nLS = Ctrl\nRS = C, Mouse3\n\
             DpadDown = Down\nDpadRight = E, Right\n\
             Focus = CapsLock, Mouse4\n",
        )
        .expect("stock bindings parse")
    }

    #[test]
    fn radio_skips_automatic_stick_routes_but_keeps_manual_control() {
        for wheel in [false, true] {
            assert_eq!(positional_mode(wheel, false, true, true), 0);
            assert_eq!(positional_mode(wheel, true, false, true), 2);
        }
        assert_eq!(positional_mode(true, false, false, false), 1);
        assert_eq!(positional_mode(false, false, true, false), 3);
    }

    #[test]
    fn parse_supports_extended_keys_and_vehicle_options() {
        let b = parse(
            "KeyboardDriving = 0\n\
             VehicleAutoCenter = off\n\
             Focus = CapsLock, Mouse4\n\
             Handbrake = none\n\
             AircraftYawLeft = Mouse4\n\
             AircraftYawRight = Mouse5\n\
             RightStickMouse = LAlt\n",
        )
        .expect("extended bindings parse");
        assert!(!b.vehicle.keyboard_driving);
        assert_eq!(b.vehicle.auto_center, AutoCenterMode::Off);
        assert_eq!(b.focus, vec![0x14, 5]);
        assert_eq!(b.handbrake, 0);
        assert_eq!(b.aircraft_yaw_left, 5);
        assert_eq!(b.aircraft_yaw_right, 6);
        assert_eq!(b.right_stick_mouse, 0xA4);
    }

    #[test]
    fn legacy_repair_menu_return_uses_advertised_ctrl_and_backspace() {
        use larp_core::pad::PadControl;

        for profile in ["modern", "classic"] {
            let imported = import_legacy_controls(&format!("profile = {profile}\n"))
                .expect("legacy profile imports");
            let b = parse(&imported).expect("imported bindings parse");
            let bound = bound_keys_of(&b);
            assert_eq!(
                bound
                    .iter()
                    .find(|(control, _)| *control == PadControl::B)
                    .unwrap()
                    .1,
                vec![0x11, 8],
                "the return prompt advertises Ctrl first and keeps Backspace"
            );
            // A shop can be detected as a frontend menu, keep MenuMouse off
            // without a script camera, or use a script camera of its own.
            for (ui, screen, cinematic) in [
                (UiMode::Menu, Some("shop_menu"), false),
                (UiMode::None, Some("shop_menu"), false),
                (UiMode::None, None, true),
            ] {
                for vk in [0xA2, 0xA3, 8] {
                    let keys = [ks(vk)];
                    let pad = eval_pad(
                        &b,
                        |vk| key_held(&keys, vk),
                        &keys,
                        Seat::Driver,
                        cinematic,
                        false,
                        pad_ui_mode(ui, screen),
                        PadState::default(),
                        0,
                        [0.0; 2],
                    );
                    assert_eq!(pad.buttons, B, "{profile} repair return with key {vk:#x}");
                    assert_eq!(pad.left_y, 0.0, "return must not also lean the vehicle");
                    assert_eq!((pad.left_trigger, pad.right_trigger), (0.0, 0.0));
                }
            }
        }
    }

    #[test]
    fn hotwire_prompts_export_keyboard_sticks_and_d_j_send_both_axes() {
        use larp_core::pad::PadControl as C;
        let b = parse(DEFAULT_BINDINGS_INI).expect("default bindings parse");
        let bound = bound_keys_of(&b);
        for (control, key) in [
            (C::LeftStickUp, b'W'), (C::LeftStickLeft, b'A'),
            (C::LeftStickDown, b'S'), (C::LeftStickRight, b'D'),
            (C::RightStickUp, b'I'), (C::RightStickLeft, b'J'),
            (C::RightStickDown, b'K'), (C::RightStickRight, b'L'),
        ] {
            assert_eq!(bound.iter().find(|(c, _)| *c == control).unwrap().1, vec![key]);
        }
        let keys = [ks(b'D'), ks(b'J')];
        for seat in [Seat::None, Seat::Driver] {
            let pad = eval_pad(
                &b, |key| key_held(&keys, key), &keys, seat, false, false,
                UiMode::None, PadState::default(), 0, [0.4, 0.7],
            );
            assert_eq!((pad.left_x, pad.left_y), (1.0, 0.0), "D moves the left stick right");
            assert_eq!((pad.right_x, pad.right_y), (-1.0, 0.0), "J moves the right stick left");
        }
        let mouse = eval_pad(
            &b, |_| false, &[], Seat::None, false, false,
            UiMode::None, PadState::default(), 0, [0.4, 0.7],
        );
        assert_eq!((mouse.right_x, mouse.right_y), (0.4, 0.7), "exporting keys does not alter mouse routing");
    }

    #[test]
    fn hotwire_prompts_follow_rebound_right_stick_axes() {
        use larp_core::pad::PadControl as C;
        let mut rebound = DEFAULT_BINDINGS_INI.to_owned();
        for (control, keys) in [("LookUp", "T"), ("LookLeft", "U, J"), ("LookDown", "G"), ("LookRight", "H")] {
            rebound = upsert_ini_key(&rebound, control, &[], keys);
        }
        let b = parse(&rebound).expect("rebound minigame keys parse");
        let bound = bound_keys_of(&b);
        for (control, keys) in [
            (C::RightStickUp, vec![b'T']), (C::RightStickLeft, vec![b'U', b'J']),
            (C::RightStickDown, vec![b'G']), (C::RightStickRight, vec![b'H']),
        ] {
            assert_eq!(bound.iter().find(|(c, _)| *c == control).unwrap().1, keys);
        }
        let keys = [ks(b'D'), ks(b'U')];
        let pad = eval_pad(
            &b, |key| key_held(&keys, key), &keys, Seat::None, false, false,
            UiMode::None, PadState::default(), 0, [0.0; 2],
        );
        assert_eq!((pad.left_x, pad.right_x), (1.0, -1.0));
    }

    #[test]
    fn modern_pc_default_and_reset_keep_original_ground_flight_and_drag_keys() {
        let seed = modern_default_bindings();
        let b = parse(&seed).expect("Modern default parses");
        assert_eq!(b.legacy.profile.as_deref(), Some("modern"));
        for (key, expected) in [
            (0x20, A), (0xA0, LEFT_STICK), (0xA2, B), (b'R', X),
            (b'F', Y), (b'E', Y), (b'M', VIEW), (b'V', DOWN | X),
            (b'1', UP), (b'2', DOWN), (b'3', LEFT), (b'4', RIGHT),
        ] {
            let keys = [ks(key)];
            let pad = eval_pad(&b, |key| key_held(&keys, key), &keys, Seat::None,
                false, false, UiMode::None, PadState::default(), 0, [0.0; 2]);
            assert_eq!(pad.buttons, expected, "Modern PC key {key:#x}");
        }
        assert_eq!((b.aircraft_yaw_left, b.aircraft_yaw_right), (b'A', b'D'));
        assert_eq!(b.legacy.left_stick_drag, [0xBC]);
        assert_eq!(b.legacy.right_stick_drag, [0xBE]);
        for (index, keys) in [(0, vec![b'W', 0x6B]), (1, vec![b'S', 0x6D]),
            (2, vec![0x68]), (3, vec![0x65]), (4, vec![0x64]), (5, vec![0x66]),
            (6, vec![0x20]), (7, vec![b'G'])] {
            assert_eq!(b.legacy.flight[index].as_ref(), Some(&keys));
        }
        assert!(b.vehicle_duck.is_empty(), "original Modern does not invent an unconfigured headlights key");
        assert_eq!((b.native_actions.headlights, b.native_actions.quick_throw,
            b.native_actions.switch_shoulder, b.native_actions.dive), (0, 0, 0, 0));
        assert_eq!(CONTROLS.iter().find(|meta| meta.key == "AircraftYawLeft").unwrap().default_text, "A");
        assert_eq!(CONTROLS.iter().find(|meta| meta.key == "AircraftYawRight").unwrap().default_text, "D");
    }

    #[test]
    fn modern_space_keeps_vehicle_context_buttons_without_changing_native_customs() {
        let b = parse(&modern_default_bindings()).unwrap();
        let space = [ks(0x20)];
        let sample = |keys: &[KeyState], seat, cinematic, ui| eval_pad(&b,
            |key| key_held(keys, key), keys, seat, cinematic, false, ui,
            PadState::default(), 0, [0.0; 2]);
        assert_eq!(sample(&space, Seat::None, false, UiMode::None).buttons, A);
        assert_eq!(sample(&space, Seat::Driver, false, UiMode::None).buttons, A);
        assert_eq!(sample(&space, Seat::BoatDriver, false, UiMode::None).buttons, X);
        assert_eq!(sample(&space, Seat::AircraftPilot, false, UiMode::None).buttons, RIGHT_SHOULDER);
        assert_eq!(sample(&space, Seat::Driver, true, UiMode::None).buttons, B);
        assert_eq!(sample(&space, Seat::Driver, false, UiMode::Menu).buttons, A, "menu confirm stays A");
        let navigation = [ks(0x28), ks(0x20)];
        for seat in [Seat::Driver, Seat::BoatDriver, Seat::AircraftPilot] {
            assert_eq!(sample(&navigation, seat, false, UiMode::None).buttons, DOWN | X);
        }
        let native = stock_bindings();
        assert_eq!(eval_pad(&native, |key| key_held(&space, key), &space, Seat::Driver,
            true, false, UiMode::None, PadState::default(), 0, [0.0; 2]).buttons, X);
    }

    #[test]
    fn original_lmb_melee_is_opt_in_and_never_adds_x_in_other_contexts() {
        let sample = |enabled, on_foot, wheel, held, unarmed| {
            let mut buttons = RIGHT_SHOULDER;
            apply_lmb_melee(enabled, on_foot, wheel, held, unarmed, &mut buttons);
            buttons
        };
        assert_eq!(sample(true, true, false, true, Some(true)), RIGHT_SHOULDER | X);
        for (enabled, on_foot, wheel, held, unarmed) in [
            (false, true, false, true, Some(true)), (true, false, false, true, Some(true)),
            (true, true, true, true, Some(true)), (true, true, false, false, Some(true)),
            (true, true, false, true, Some(false)), (true, true, false, true, None),
        ] {
            assert_eq!(sample(enabled, on_foot, wheel, held, unarmed), RIGHT_SHOULDER);
        }
        for held in [true, true, false] {
            assert_eq!(sample(true, true, false, held, Some(true)) & X, if held { X } else { 0 });
        }
    }

    #[test]
    fn legacy_melee_configuration_round_trips_and_explicit_off_stays_off() {
        let enabled = parse(&import_legacy_controls("profile=modern\nlmb_melee=1\n").unwrap()).unwrap();
        assert!(enabled.legacy.lmb_melee);
        let disabled = parse("LegacyLmbMelee=0\n").unwrap();
        assert!(!disabled.legacy.lmb_melee);
        assert!(parse("Legacy_lmb_melee=1\n").unwrap().legacy.lmb_melee);
    }

    #[test]
    fn vehicle_duck_keeps_old_lamp_key_and_respects_existing_explicit_profiles() {
        let upgraded = parse("LegacyProfile = modern\nHeadlights = H\n").unwrap();
        assert_eq!(upgraded.vehicle_duck, [b'H']);
        assert_eq!(effective_native_action_settings(&upgraded).headlights, 0, "no second lamp toggle");
        let native = parse("Headlights = H\nA = Mouse4\n").unwrap();
        assert!(native.vehicle_duck.is_empty());
        assert_eq!(effective_native_action_settings(&native).headlights, b'H');
        assert_eq!(native.buttons, [(5, A)], "existing explicit native binding stays untouched");
        for unbound in ["none", ""] {
            let b = parse(&format!("LegacyProfile = modern\nHeadlights = H\nVehicleDuck = {unbound}\n")).unwrap();
            assert!(b.vehicle_duck.is_empty());
            assert_eq!(effective_native_action_settings(&b).headlights, b'H');
        }
        let imported = parse(&import_legacy_controls("profile = modern\nheadlights = J\n").unwrap()).unwrap();
        assert_eq!(imported.vehicle_duck, [b'J'], "the user's configured old lamp/duck key wins");
        let classic = parse(&import_legacy_controls("profile = classic\n").unwrap()).unwrap();
        assert_eq!(classic.vehicle_duck, [b'H']);
    }

    #[test]
    fn vehicle_duck_is_held_until_release_and_never_leaks_into_menus_or_on_foot() {
        let b = parse(&upsert_ini_key(DEFAULT_BINDINGS_INI, "VehicleDuck", &[], "H")).unwrap();
        let sample = |keys: &[KeyState], seat, ui, cinematic, radial| eval_pad(
            &b, |key| key_held(keys, key), keys, seat, cinematic, radial, ui,
            PadState::default(), 0, [0.0; 2]);
        for held in [true, true, true, false, false] {
            let keys: Vec<KeyState> = held.then(|| ks(b'H')).into_iter().collect();
            let pad = sample(&keys, Seat::Driver, UiMode::None, false, false);
            assert_eq!(pad.buttons, if held { B } else { 0 });
            assert_eq!((pad.left_y, pad.left_trigger, pad.right_trigger), (0.0, 0.0, 0.0));
        }
        let keys = [ks(b'H')];
        for (seat, ui, cinematic, radial) in [(Seat::None, UiMode::None, false, false),
            (Seat::Driver, UiMode::Menu, false, false), (Seat::Driver, UiMode::Map, false, false),
            (Seat::Driver, UiMode::None, true, false), (Seat::Driver, UiMode::None, false, true)] {
            assert_eq!(sample(&keys, seat, ui, cinematic, radial).buttons, 0);
        }
    }

    #[test]
    fn vehicle_duck_rebindings_do_not_also_handbrake_or_lean() {
        for (name, vk) in [("Space", 0x20), ("Ctrl", 0xA2), ("Shift", 0xA0)] {
            let b = parse(&upsert_ini_key(DEFAULT_BINDINGS_INI, "VehicleDuck", &[], name)).unwrap();
            let keys = [ks(vk)];
            let pad = eval_pad(&b, |key| key_held(&keys, key), &keys, Seat::Driver,
                false, false, UiMode::None, PadState::default(), 0, [0.0; 2]);
            assert_eq!(pad.buttons, B, "{name} only drives the configured duck action");
            assert_eq!((pad.left_y, pad.left_trigger, pad.right_trigger), (0.0, 0.0, 0.0));
            let released = eval_pad(&b, |_| false, &[], Seat::Driver,
                false, false, UiMode::None, PadState::default(), 0, [0.0; 2]);
            assert_eq!(released.buttons, 0);
        }
        let b = parse(&upsert_ini_key(DEFAULT_BINDINGS_INI, "VehicleDuck", &[], "Space")).unwrap();
        let keys = [ks(0x20)];
        let on_foot = eval_pad(&b, |key| key_held(&keys, key), &keys, Seat::None,
            false, false, UiMode::None, PadState::default(), 0, [0.0; 2]);
        assert_eq!(on_foot.buttons, A, "Space keeps the original Modern jump on foot");
    }

    #[test]
    fn phone_return_claims_ctrl_without_stopping_wasd_or_pressing_handbrake() {
        let mut b = parse(DEFAULT_BINDINGS_INI).unwrap();
        b.handbrake = 0x11;
        let keys = [ks(0xA2), ks(b'W')];
        let mut buttons = 0;
        let remaining = route_phone_cancel(&b, &keys, || true, &mut buttons).unwrap();
        assert_eq!(buttons, B);
        assert_eq!(remaining.iter().map(|key| key.virtual_key).collect::<Vec<_>>(), [b'W']);
        let pad = eval_pad(&b, |key| key_held(&remaining, key), &remaining, Seat::Driver,
            false, false, UiMode::None, PadState { buttons, ..Default::default() }, 0, [0.0; 2]);
        assert_eq!(pad.buttons, B);
        assert_eq!((pad.left_y, pad.left_trigger, pad.right_trigger), (0.0, 0.0, 1.0));
        assert!(route_phone_cancel(&b, &keys, || false, &mut 0).is_none());
        let rebound = parse(&upsert_ini_key(DEFAULT_BINDINGS_INI, "B", &[], "RCtrl, Backspace")).unwrap();
        assert!(route_phone_cancel(&rebound, &[ks(0xA2)], || true, &mut 0).is_none());
        assert!(route_phone_cancel(&rebound, &[ks(0xA3)], || true, &mut 0).is_some());
    }

    #[test]
    fn legacy_aliases_numbers_and_mouse_fallbacks_keep_the_original_claims() {
        let modern = parse(&modern_default_bindings()).unwrap();
        for (mouse, bit) in [(4, RIGHT_STICK), (5, LEFT_SHOULDER), (6, RIGHT_SHOULDER)] {
            assert!(modern.buttons.contains(&(mouse, bit)));
        }
        let classic = parse(&import_legacy_controls("profile = classic\n").unwrap()).unwrap();
        assert!(!classic.buttons.iter().any(|(key, bit)| *key == 5 && *bit == LEFT_SHOULDER));
        assert!(!classic.buttons.iter().any(|(key, bit)| *key == 6 && *bit == RIGHT_SHOULDER));
        let moved = parse(&import_legacy_controls("profile = modern\nMoveUp = Mouse4\n").unwrap()).unwrap();
        assert_eq!(moved.axes[5], [5]);
        assert!(!moved.buttons.iter().any(|(key, bit)| *key == 5 && *bit == LEFT_SHOULDER));
        let custom = parse(&import_legacy_controls("profile = custom\na = J\nsprint = K\nx = none\njump = R\nmoveup = I\nrt = Mouse5\n").unwrap()).unwrap();
        assert!(custom.buttons.contains(&(b'J', A)));
        assert!(!custom.buttons.contains(&(b'K', A)));
        assert!(!custom.buttons.iter().any(|(_, bit)| *bit == X));
        assert_eq!(custom.axes[5], [b'I']);
        assert_eq!(custom.axes[1], [6]);
        assert!(!custom.buttons.iter().any(|(key, bit)| *key == 6 && *bit == RIGHT_SHOULDER));
        assert!(custom.buttons.contains(&(b'1', UP)));
    }

    #[test]
    fn original_preset_additions_respect_explicit_unbinds_and_custom_profiles() {
        let modern = parse(&import_legacy_controls("profile = modern\nflight_pitch_down = none\nleft_stick_drag = none\n").unwrap()).unwrap();
        assert_eq!(modern.legacy.flight[2], Some(Vec::new()));
        assert!(modern.legacy.left_stick_drag.is_empty());
        let custom = parse(&import_legacy_controls("profile = custom\na = Mouse4\n").unwrap()).unwrap();
        assert!(custom.legacy.flight.iter().all(Option::is_none));
        assert!(custom.legacy.left_stick_drag.is_empty());
        assert!(custom.buttons.contains(&(5, A)));
    }

    #[test]
    fn repair_ctrl_return_preserves_driving_and_rebound_controls() {
        let imported = import_legacy_controls("profile = modern\nreload = RCtrl\n")
            .expect("rebound legacy controls import");
        let b = parse(&imported).expect("imported bindings parse");
        let pad = |b: &Bindings, vk, seat, cinematic| {
            let keys = [ks(vk)];
            eval_pad(
                b,
                |vk| key_held(&keys, vk),
                &keys,
                seat,
                cinematic,
                false,
                UiMode::None,
                PadState::default(),
                0,
                [0.0; 2],
            )
        };
        let driving = pad(&b, 0xA3, Seat::Driver, false);
        assert_eq!(
            driving.buttons, 0,
            "ordinary driving still claims Ctrl for lean"
        );
        assert_eq!(driving.left_y, -1.0);
        let return_key = pad(&b, 0xA3, Seat::Driver, true);
        assert_eq!(return_key.buttons, B);
        assert_eq!(return_key.left_y, 0.0);
        let other_ctrl = pad(&b, 0xA2, Seat::Driver, true);
        assert_eq!(
            other_ctrl.buttons, 0,
            "LCtrl must not activate a rebound RCtrl return"
        );
        assert_eq!(other_ctrl.left_y, -1.0);
        assert_eq!(pad(&b, 0xA3, Seat::None, false).buttons, B);
        // Native default Ctrl remains the on-foot Left Stick click; its
        // independent native Dive action is not remapped by legacy return.
        let stock = stock_bindings();
        assert_eq!(pad(&stock, 0xA2, Seat::None, false).buttons, LEFT_STICK);
        let stock_driver = pad(&stock, 0xA2, Seat::Driver, false);
        assert_eq!(stock_driver.buttons, LEFT_STICK);
        assert_eq!(stock_driver.left_y, -1.0);
    }

    #[test]
    fn driving_allows_left_stick_click_on_lean_keys() {
        let press = |b: &Bindings, vk| {
            let keys = [ks(vk)];
            eval_pad(
                b, |key| key_held(&keys, key), &keys, Seat::Driver, false, false,
                UiMode::None, PadState::default(), 0, [0.0; 2],
            )
        };
        for ctrl in [0xA2, 0xA3] {
            let pad = press(&stock_bindings(), ctrl);
            assert_eq!(pad.buttons, LEFT_STICK);
            assert_eq!(pad.left_y, -1.0);
        }
        let custom = parse("LS = Shift\nA = Shift\n").unwrap();
        assert_eq!(press(&custom, 0xA0).buttons, LEFT_STICK);
        assert_eq!(press(&custom, 0xA2).buttons, 0);
        let numpad = parse("LS = Num2\n").unwrap();
        assert_eq!(press(&numpad, 0x62).buttons, LEFT_STICK);
    }

    #[test]
    fn driving_remaps_gas_brake_lean_handbrake_and_cinematic_auto_drive() {
        let b = stock_bindings();
        let keys = [ks(b'W'), ks(0xA0), ks(0x20)];
        let held = |vk: u8| key_held(&keys, vk);
        let pad = eval_pad(&b, held, &keys, Seat::Driver, false, false, UiMode::None, PadState::default(), 0, [0.0; 2]);
        assert_eq!(pad.right_trigger, 1.0);
        assert_eq!(pad.left_trigger, 0.0);
        assert_eq!(pad.left_y, 1.0);
        assert_eq!(pad.buttons, A, "Space sends A handbrake and suppresses X");

        // Driving with Shift alone (A = Shift, Enter) leans forward without pressing A handbrake.
        let lean_only = eval_pad(
            &b,
            |vk| key_held(&[ks(0xA0)], vk),
            &[ks(0xA0)],
            Seat::Driver,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
        );
        assert_eq!(lean_only.left_y, 1.0);
        assert_eq!(lean_only.buttons, 0, "Shift leans while driving without triggering A handbrake");

        // Normal driving: LMB fires RB, RMB does not brake or press LB.
        let lmb = eval_pad(&b, |vk| vk == 1, &[], Seat::Driver, false, false, UiMode::None, PadState::default(), 0, [0.0; 2]);
        assert_eq!(lmb.buttons, RIGHT_SHOULDER);
        assert_eq!(lmb.right_trigger, 0.0);
        let rmb = eval_pad(&b, |vk| vk == 2, &[], Seat::Driver, false, false, UiMode::None, PadState::default(), 0, [0.0; 2]);
        assert_eq!(rmb.buttons, 0);
        assert_eq!(rmb.left_trigger, 0.0);

        // Radial wheel suppresses LMB -> RB.
        let wheel = eval_pad(&b, |vk| vk == 1, &[], Seat::Driver, false, true, UiMode::None, PadState::default(), 0, [0.0; 2]);
        assert_eq!(wheel.buttons, 0);

        // Cinematic Camera: Space yields back to X (Auto Drive), LMB/RMB stay RT/LT.
        let cin = eval_pad(
            &b,
            |vk| vk == 0x20 || vk == 1 || vk == 2,
            &[ks(0x20)],
            Seat::Driver,
            true,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
        );
        assert_eq!(cin.buttons, X);
        assert_eq!((cin.left_trigger, cin.right_trigger), (1.0, 1.0));

        // Hold D-Pad Down (Quick Nav / Camera overlay) in a car yields Space -> X
        // (`CAMERA 1 / 2 / 3 [Space]`) while keeping W accelerating.
        let qnav_keys = [ks(b'W'), ks(40), ks(0x20)];
        let qnav = eval_pad(
            &b,
            |vk| key_held(&qnav_keys, vk),
            &qnav_keys,
            Seat::Driver,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
        );
        assert_eq!(qnav.right_trigger, 1.0);
        assert_eq!(qnav.buttons, DOWN | X, "Hold Down + Space sends X for CAMERA 1/2/3, not A handbrake");

        // Literal X key in a car always sends Xbox X without triggering Handbrake.
        let lit_x = eval_pad(
            &b,
            |vk| vk == b'X',
            &[ks(b'X')],
            Seat::Driver,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
        );
        assert_eq!(lit_x.buttons, X);
    }

    #[test]
    fn a_click_that_brings_the_window_to_the_front_presses_nothing() {
        // `WM_MOUSEACTIVATE`'s lParam: the hit test, then the mouse message.
        let activate = |hit: u32, mouse: u32| ((mouse as isize) << 16) | hit as isize;
        let client = activate(wm::HTCLIENT, wm::WM_LBUTTONDOWN);
        ACTIVATING.store(0, Relaxed);
        FOCUS_CLICK.store(0, Relaxed);
        // The activating click: its down and its up are not seen.
        assert!(!focus_click(wm::WM_MOUSEACTIVATE, 0, client));
        assert_ne!(ignored_buttons() & (1 << 1), 0);
        assert!(focus_click(wm::WM_LBUTTONDOWN, 0, 0));
        assert_eq!(FOCUS_CLICK.load(Relaxed), 1 << 1);
        assert!(focus_click(wm::WM_LBUTTONUP, 0, 0));
        assert_eq!(FOCUS_CLICK.load(Relaxed), 0);
        // The next click, in the window already in front, is a click.
        assert!(!focus_click(wm::WM_LBUTTONDOWN, 0, 0));
        assert!(!focus_click(wm::WM_LBUTTONUP, 0, 0));
        // Mouse5 (XBUTTON2) activating, then the focus lost before its up:
        // nothing stays ignored, and no later click is taken for it.
        assert!(!focus_click(wm::WM_MOUSEACTIVATE, 0, activate(wm::HTCLIENT, wm::WM_XBUTTONDOWN)));
        assert!(focus_click(wm::WM_XBUTTONDOWN, 2 << 16, 0));
        assert_eq!(FOCUS_CLICK.load(Relaxed), 1 << 6);
        assert!(!focus_click(wm::WM_KILLFOCUS, 0, 0));
        assert_eq!(FOCUS_CLICK.load(Relaxed), 0);
        assert!(!focus_click(wm::WM_RBUTTONDOWN, 0, 0));
        // A focus lost between the activation and its click: no click is eaten.
        assert!(!focus_click(wm::WM_MOUSEACTIVATE, 0, client));
        assert!(!focus_click(wm::WM_KILLFOCUS, 0, 0));
        assert!(!focus_click(wm::WM_LBUTTONDOWN, 0, 0));
        assert!(!focus_click(wm::WM_LBUTTONUP, 0, 0));
        // A framed window activated from its title bar: that click is the
        // frame's (`WM_NCLBUTTONDOWN`), and the first click inside is a click.
        assert!(!focus_click(wm::WM_MOUSEACTIVATE, 0, activate(wm::HTCAPTION, wm::WM_NCLBUTTONDOWN)));
        assert!(!focus_click(wm::WM_NCLBUTTONDOWN, 0, 0));
        assert!(!focus_click(wm::WM_LBUTTONDOWN, 0, 0));
        assert!(!focus_click(wm::WM_LBUTTONUP, 0, 0));
        assert_eq!(FOCUS_CLICK.load(Relaxed), 0);
        // Activation with no client button down must not eat the next click.
        assert!(!focus_click(wm::WM_MOUSEACTIVATE, 0, activate(wm::HTCLIENT, wm::WM_MOUSEMOVE)));
        assert!(!focus_click(wm::WM_LBUTTONDOWN, 0, 0));
        // Native bindings ignore an activating button too.
        assert!(!focus_click(wm::WM_MOUSEACTIVATE, 0, activate(wm::HTCLIENT, wm::WM_RBUTTONDOWN)));
        assert!(focus_click(wm::WM_RBUTTONDOWN, 0, 0));
        assert_ne!(ignored_buttons() & (1 << 2), 0);
        assert!(focus_click(wm::WM_RBUTTONUP, 0, 0));
        assert_eq!(ignored_buttons() & (1 << 2), 0);
    }

    #[test]
    fn controller_cursor_yields_to_keyboard_menu_and_unlock() {
        assert!(pad_cursor_hidden(false, true, false, false));
        assert!(pad_cursor_hidden(true, false, false, false));
        assert!(!pad_cursor_hidden(true, false, true, false));
        assert!(!pad_cursor_hidden(true, true, false, true));
        assert!(!pad_cursor_hidden(false, false, false, false));
    }

    #[test]
    fn boat_driver_keeps_space_as_x_jump_with_ws_throttle() {
        let b = stock_bindings();
        let keys = [ks(b'W'), ks(0x20)];
        let held = |vk: u8| key_held(&keys, vk);
        let pad = eval_pad(&b, held, &keys, Seat::BoatDriver, false, false, UiMode::None, PadState::default(), 0, [0.0; 2]);
        assert_eq!(pad.right_trigger, 1.0);
        assert_eq!(pad.buttons, X, "Boats keep Space as X for boat-to-boat jump");
    }

    #[test]
    fn aircraft_pilot_maps_q_e_to_x_b_yaw_and_space_to_shoot_and_focus() {
        let b = stock_bindings();
        let q = eval_pad(&b, |vk| vk == b'Q', &[ks(b'Q')], Seat::AircraftPilot, false, false, UiMode::None, PadState::default(), 0, [0.0; 2]);
        assert_eq!(q.buttons, X);
        let e = eval_pad(&b, |vk| vk == b'E', &[ks(b'E')], Seat::AircraftPilot, false, false, UiMode::None, PadState::default(), 0, [0.0; 2]);
        assert_eq!(e.buttons, B);
        let right = eval_pad(&b, |vk| vk == 39, &[ks(39)], Seat::AircraftPilot, false, false, UiMode::None, PadState::default(), 0, [0.0; 2]);
        assert_eq!(right.buttons, RIGHT);
        let space = eval_pad(&b, |vk| vk == 0x20, &[ks(0x20)], Seat::AircraftPilot, false, false, UiMode::None, PadState::default(), 0, [0.0; 2]);
        assert_eq!(space.buttons, RIGHT_SHOULDER);
        let focus = eval_pad(&b, |vk| vk == 0x14, &[ks(0x14)], Seat::None, false, false, UiMode::None, PadState::default(), 0, [0.0; 2]);
        assert_eq!(focus.buttons, LEFT_STICK | RIGHT_STICK);

        // Hold D-Pad Down in aircraft yields Space -> X (CAMERA 1/2/3) and Q -> RB (MARKERS).
        let air_qnav = eval_pad(
            &b,
            |vk| vk == 40 || vk == 0x20 || vk == b'Q',
            &[ks(40), ks(0x20), ks(b'Q')],
            Seat::AircraftPilot,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
        );
        assert_eq!(air_qnav.buttons, DOWN | X | RIGHT_SHOULDER);
    }

    #[test]
    fn controller_prompts_are_independent_of_keyboard_input() {
        for (style, expected) in [
            ("xbox", PromptMode::Xbox),
            ("playstation", PromptMode::PlayStation),
            ("auto", PromptMode::Auto),
            ("keys", PromptMode::Auto),
        ] {
            let b = parse(&format!("Enabled = 0\nPrompts = {style}")).unwrap();
            assert_eq!(controller_prompts(&b), expected);
            assert!(!b.enabled);
        }
    }

    #[test]
    fn vk_name_round_trips_and_default_bindings_and_upsert_work() {
        for vk in [1u8, 2, 4, 5, 6, 8, 9, 13, 16, 17, 18, 0x14, 27, 32, 37, 38, 39, 40, b'A', b'Z', b'0', b'9', 0x60, 0x69, 0x70, 0x7B, 0xA0, 0xA5, 0xDB, 0xDD] {
            let name = vk_name(vk);
            assert_eq!(key(&name), Some(vk), "round-trip failed for {vk:#x} ({name})");
        }
        let parsed = parse(DEFAULT_BINDINGS_INI).expect("DEFAULT_BINDINGS_INI must parse");
        assert!(parsed.vehicle.keyboard_driving);
        assert_eq!(parsed.vehicle.auto_center, AutoCenterMode::Auto);
        assert_eq!(parsed.sprint_mode, SprintMode::TapA);
        assert!(parsed.sprint.is_empty());
        assert_eq!(parsed.focus, vec![0x14]);
        assert_eq!(parsed.aircraft_yaw_left, b'Q');
        assert_eq!(parsed.aircraft_yaw_right, b'E');

        let updated = upsert_ini_key("# keep comment\nYawLeft = Q\nInvertY = 0\n", "AircraftYawLeft", &["YawLeft"], "Z");
        assert!(updated.contains("# keep comment"));
        assert!(updated.contains("AircraftYawLeft = Z"));
        assert!(!updated.contains("YawLeft = Q"));
        let cleared = parse("X = none\nRT = unbound\n").expect("unbound buttons/axes parse");
        assert!(!cleared.buttons.iter().any(|&(_, bit)| bit == X));
        assert!(cleared.axes[1].is_empty());

        use larp_core::pad::PadControl as C;
        let bound = bound_keys_of(&parsed);
        let keys_of = |c: C| bound.iter().find(|(k, _)| *k == c).map(|(_, v)| v.clone()).unwrap_or_default();
        assert_eq!(keys_of(C::A), vec![32, 13], "Modern A prompts show Space first, then Enter");
        assert_eq!(keys_of(C::X), vec![b'R', b'V']);
        assert_eq!(keys_of(C::Y), vec![b'F', b'E']);
        assert_eq!(keys_of(C::RightTrigger), vec![1, b'X']);
        assert_eq!(keys_of(C::LeftTrigger), vec![2, b'Z']);
        assert_eq!(keys_of(C::LeftStickUp), vec![b'W']);
        assert_eq!(keys_of(C::Right), vec![39, b'4']);
        assert_eq!(keys_of(C::RightStickUp), vec![b'I']);

        // Dedicated Sprint key in tap/holda mode also surfaces Shift on A prompts; click/hold (LS) does not.
        let tap_sprint = parse("Sprint = Shift\nSprintMode = tap\nA = Enter\n").expect("tap sprint parses");
        let tap_bound = bound_keys_of(&tap_sprint);
        assert_eq!(
            tap_bound.iter().find(|(k, _)| *k == C::A).map(|(_, v)| v.clone()).unwrap_or_default(),
            vec![16, 13]
        );
        let click_sprint = parse("Sprint = Shift\nSprintMode = click\nA = Enter\n").expect("click sprint parses");
        assert_eq!(
            click_sprint_keys(&click_sprint),
            vec![13]
        );

        // Legacy v2026.12.05 bindings.ini (Enabled, MouseSensitivity, unknown keys, [section]) parses cleanly.
        let legacy = parse(
            "[Controls]\n\
             Enabled = on\n\
             MouseSensitivity = 0.0020\n\
             InvertY = off\n\
             VehicleAutoCenter = on\n\
             MenuMouse = on\n\
             Prompts = auto\n\
             UnknownLegacyKey = 123\n\
             A = Shift, Enter\n\
             LookUp = I\n",
        )
        .expect("legacy v2026.12.05 bindings.ini parses");
        assert!(legacy.enabled);
        assert_eq!(legacy.aim.sensitivity, Some(0.0020));
        assert_eq!(legacy.vehicle.auto_center, AutoCenterMode::On);
        assert_eq!(legacy.axes[9], vec![b'I']);

        let disabled = parse("Enabled = off\nA = Shift\n").expect("Enabled=off parses");
        assert!(!disabled.enabled);

        // Fallback path resolution checks package root, exe dir, and auto-create target.
        let tmp = std::env::temp_dir().join(format!("larp-mnk-resolve-{}", std::process::id()));
        let bin = tmp.join("bin");
        let lad = tmp.join("lad");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(tmp.join("options.ini"), "frame_rate = 60\n").unwrap();
        // No bindings.ini anywhere -> chooses package root beside options.ini to auto-create.
        assert_eq!(
            resolve_bindings_path(None, Some(&bin), Some(&lad)),
            (tmp.join("bindings.ini"), false)
        );
        // Dropping bindings.ini beside bin\larp.exe (old v2026.12.05 habit) is found automatically.
        std::fs::write(bin.join("bindings.ini"), "A = Shift\n").unwrap();
        assert_eq!(
            resolve_bindings_path(None, Some(&bin), Some(&lad)),
            (bin.join("bindings.ini"), true)
        );
        // Package root bindings.ini takes precedence over bin\bindings.ini.
        std::fs::write(tmp.join("bindings.ini"), "A = Shift\n").unwrap();
        assert_eq!(
            resolve_bindings_path(None, Some(&bin), Some(&lad)),
            (tmp.join("bindings.ini"), true)
        );
        // Default bindings include the same IJKL fallback used by their prompts.
        assert_eq!(parsed.axes[6], vec![b'J']);
        assert_eq!(parsed.axes[7], vec![b'L']);
        assert_eq!(parsed.axes[8], vec![b'K']);
        assert_eq!(parsed.axes[9], vec![b'I']);

        // Positional 360-degree virtual stick holds exact angle steady when mouse stops,
        // clamps radially to the unit circle, and slides smoothly around the perimeter.
        let mut ms = Mouse::default();
        ms.update_positional_stick([200, 0], 0.135);
        assert!((ms.stick[0] - 1.0).abs() < 1e-5 && ms.stick[1].abs() < 1e-5);
        // Zero mouse movement must keep the exact held position (never snap back to 0).
        ms.update_positional_stick([0, 0], 0.135);
        assert!((ms.stick[0] - 1.0).abs() < 1e-5 && ms.stick[1].abs() < 1e-5);
        // Moving diagonally up-left pulls cleanly inside/along the unit circle.
        ms.update_positional_stick([-100, -100], 0.135);
        assert!(ms.stick[0].hypot(ms.stick[1]) <= 1.0 + 1e-5);
        assert!(ms.stick[1] > 0.0);

        // Diagonal WASD left stick normalizes cleanly to unit circle (radius 1.0, not sqrt(2)).
        let diag = eval_pad(
            &parsed,
            |vk| vk == b'W' || vk == b'D',
            &[ks(b'W'), ks(b'D')],
            Seat::None,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
        );
        assert!((diag.left_x.hypot(diag.left_y) - 1.0).abs() < 1e-4);

        // Scripted/cinematic vehicle camera keeps W/S on left_y when Shift/Ctrl are not held.
        let cin_ws = eval_pad(
            &parsed,
            |vk| vk == b'W',
            &[ks(b'W')],
            Seat::Driver,
            true,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
        );
        assert_eq!(cin_ws.right_trigger, 1.0);
        assert_eq!(cin_ws.left_y, 1.0);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn switch_shoulder_suppresses_x_only_while_aiming_on_foot_and_native_actions_parse() {
        // An existing explicit native profile keeps its old pad layout and native actions.
        let b = stock_bindings();
        assert!(b.native_actions.enabled);
        assert!(b.native_actions.wheel_weapon_switch);
        assert_eq!(b.native_actions.headlights, b'H');
        assert_eq!(b.native_actions.quick_throw, b'G');
        assert_eq!(b.native_actions.switch_shoulder, b'X');
        assert_eq!(b.native_actions.dive, 0x11);
        assert_eq!(b.native_actions.vehicle_aim, 2);

        // Aiming on foot (Mouse2 + X): X is suppressed from Xbox X so only native shoulder swap fires.
        let aim_x = eval_pad(
            &b,
            |vk| vk == 2 || vk == b'X',
            &[ks(b'X')],
            Seat::None,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
        );
        assert_eq!(aim_x.left_trigger, 1.0);
        assert_eq!(aim_x.buttons & X, 0, "X must not send Xbox X while aiming on foot");

        // Aiming on foot (Mouse2 + Space): Space still sends Xbox X (combat roll / jump).
        let aim_space = eval_pad(
            &b,
            |vk| vk == 2 || vk == 0x20,
            &[ks(0x20)],
            Seat::None,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
        );
        assert_eq!(aim_space.buttons & X, X);

        // Walking without aiming (X alone): X still sends Xbox X normally.
        let walk_x = eval_pad(
            &b,
            |vk| vk == b'X',
            &[ks(b'X')],
            Seat::None,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
        );
        assert_eq!(walk_x.buttons & X, X);

        // When NativeActions = 0, aiming + X keeps Xbox X untouched.
        let off = parse("NativeActions = 0\nWheelWeaponSwitch = 0\nLT = Mouse2\nX = Space, X\n")
            .expect("native actions off parses");
        assert!(!off.native_actions.enabled);
        assert!(!off.native_actions.wheel_weapon_switch);
        let off_aim_x = eval_pad(
            &off,
            |vk| vk == 2 || vk == b'X',
            &[ks(b'X')],
            Seat::None,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
        );
        assert_eq!(off_aim_x.buttons & X, X);
    }

    fn click_sprint_keys(b: &Bindings) -> Vec<u8> {
        bound_keys_of(b)
            .into_iter()
            .find(|(k, _)| *k == larp_core::pad::PadControl::A)
            .map(|(_, v)| v)
            .unwrap_or_default()
    }
}
