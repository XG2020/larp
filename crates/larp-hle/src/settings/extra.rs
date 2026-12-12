//! Original F10 start options, restart and NVIDIA shader heap controls.
use std::sync::Mutex;
use super::{State, menu};

pub(super) struct Start {
    pub(super) key: &'static str,
    pub(super) values: &'static [(&'static str, &'static str)],
    pub(super) first: &'static str,
}
pub(super) const STARTS: &[Start] = &[
    Start { key: "controls", values: &[("auto", "menu.choice.auto"), ("mnk", "look.controls.mnk"), ("pad", "look.controls.pad")], first: "LARP_MNK" },
    Start { key: "prompts", values: &[("auto", "menu.choice.auto"), ("xbox", "Xbox"), ("playstation", "PlayStation"), ("keys", "look.prompts.keys")], first: "LARP_PROMPTS" },
    Start { key: "ds_triggers", values: &[("0", "menu.choice.off"), ("1", "menu.choice.on")], first: "LARP_DS_TRIGGERS" },
    Start { key: "mfg_unlocker", values: &[("0", "menu.choice.off"), ("1", "menu.choice.on")], first: "LARP_MFG_UNLOCKER" },
    Start { key: "fg_backend", values: &[("auto", "menu.choice.auto"), ("fsr", "FSR"), ("streamline", "Streamline"), ("xefg", "Intel XeFG")], first: "LARP_FG_BACKEND" },
    Start { key: "perf_overlay", values: &[("0", "menu.choice.off"), ("1", "menu.choice.on"), ("mini", "Mini")], first: "LARP_PERF_OVERLAY" },
    Start { key: "stream_budget", values: &[("", "menu.value.default"), ("2000", "2000 MB"), ("3000", "3000 MB"), ("4000", "4000 MB"), ("5000", "5000 MB"), ("6000", "6000 MB")], first: "--stream-budget" },
    Start { key: "card_budget", values: &[("", "menu.value.default"), ("4096", "4096 MB"), ("6144", "6144 MB"), ("8192", "8192 MB"), ("10240", "10240 MB"), ("12288", "12288 MB")], first: "--card-budget" },
];
pub(super) fn start(key: &str) -> Option<usize> { STARTS.iter().position(|s| s.key == key) }
pub(super) fn name(text: &'static str) -> &'static str { larp_core::i18n::lookup(text).unwrap_or(text) }
static SET_BY_MENU: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
pub fn set_by_menu(var: &'static str) { SET_BY_MENU.lock().unwrap_or_else(|e| e.into_inner()).push(var); }
pub fn clear_by_menu() { SET_BY_MENU.lock().unwrap_or_else(|e| e.into_inner()).clear(); }
pub fn is_set_by_menu(var: &str) -> bool { SET_BY_MENU.lock().unwrap_or_else(|e| e.into_inner()).contains(&var) }
pub(super) fn fixed_source(i: usize) -> Option<&'static str> {
    let var = STARTS[i].first;
    if var.starts_with("--") { return std::env::args().any(|a| a == var || a.starts_with(&format!("{var}="))).then_some(var); }
    (std::env::var_os(var).is_some_and(|v| !v.is_empty()) && !SET_BY_MENU.lock().unwrap_or_else(|e| e.into_inner()).contains(&var)).then_some(var)
}
pub(super) fn current(s: &State, i: usize) -> usize {
    let o = &STARTS[i];
    let value = fixed_source(i).and_then(|var| std::env::var(var).ok()).or_else(|| menu::value(s, o.key));
    if o.key == "controls" && fixed_source(i).is_some() { return if value.as_deref() == Some("0") { 2 } else { 1 }; }
    if o.key == "mfg_unlocker" && fixed_source(i).is_some() { return usize::from(value.as_deref().is_some_and(|v| v != "0")); }
    if o.key == "ds_triggers" {
        // Unset is Auto in the PlayStation hook: enabled when a compatible
        // controller connects. Match its explicit Off spellings as well.
        return usize::from(!value.as_deref().is_some_and(|v|
            ["0", "off", "false", "no"].iter().any(|off| v.trim().eq_ignore_ascii_case(off))));
    }
    value.and_then(|v| o.values.iter().position(|(value, _)| *value == v)).unwrap_or(0)
}
pub(super) fn set(s: &mut State, i: usize, to: usize) {
    let o = &STARTS[i];
    menu::set_value(s, o.key, (to != 0 || o.key == "ds_triggers").then_some(o.values[to].0));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(path: std::path::PathBuf) -> State {
        State {
            path, file: super::super::file::File::parse(""),
            opts: Vec::new(), menu: menu::Menu::default(), manager: None,
            live: false, applied: false,
        }
    }

    #[test]
    fn dualsense_defaults_on_and_explicit_off_survives_a_restart() {
        // Keep environment overrides private, independently of other tests
        // that exercise the process-wide PlayStation configuration.
        if std::env::var_os("LARP_TEST_DS_START_CHILD").is_none() {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "settings::extra::tests::dualsense_defaults_on_and_explicit_off_survives_a_restart"])
                .env("LARP_TEST_DS_START_CHILD", "1")
                .env_remove("LARP_DS_TRIGGERS")
                .status().unwrap();
            assert!(result.success());
            return;
        }
        let root = std::env::temp_dir().join(format!("larp-ds-start-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("settings.ini");
        let menu_path = root.join("menu_style.ini");
        let mut s = settings(path.clone());
        let index = start("ds_triggers").unwrap();
        assert_eq!(current(&s, index), 1);
        menu::set_value(&mut s, "style", Some("new"));
        set(&mut s, index, 0);
        assert_eq!(current(&s, index), 0);
        let saved = std::fs::read_to_string(&menu_path).unwrap();
        assert!(saved.contains("ds_triggers = 0\n"));
        assert!(saved.contains("style = new\n"));
        let mut reopened = settings(path);
        assert_eq!(current(&reopened, index), 0);
        set(&mut reopened, index, 1);
        assert_eq!(current(&settings(root.join("settings.ini")), index), 1);
        assert!(std::fs::read_to_string(&menu_path).unwrap().contains("ds_triggers = 1\n"));
        for off in ["0", " off ", "FALSE", "No"] {
            // SAFETY: this is the isolated child running only this test.
            unsafe { std::env::set_var("LARP_DS_TRIGGERS", off) };
            assert_eq!(current(&reopened, index), 0);
        }
        for on in ["1", " on ", "true", "yes", "auto", "2"] {
            // SAFETY: as above.
            unsafe { std::env::set_var("LARP_DS_TRIGGERS", on) };
            assert_eq!(current(&reopened, index), 1);
        }
        std::fs::remove_file(menu_path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
pub(super) fn restart() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static RESTARTING: AtomicBool = AtomicBool::new(false);
    let Ok(exe) = std::env::current_exe() else { return false };
    if RESTARTING.swap(true, Ordering::AcqRel) { return true; }
    let mut cmd = std::process::Command::new(exe);
    cmd.args(std::env::args_os().skip(1));
    for var in SET_BY_MENU.lock().unwrap_or_else(|e| e.into_inner()).iter() { cmd.env_remove(var); }
    match cmd.spawn() {
        Ok(_) => { std::process::exit(0); }
        Err(error) => { RESTARTING.store(false, Ordering::Release); tracing::warn!(%error, "F10 restart failed"); false }
    }
}

// ------------------------------------------------------------ shader heap

/// NVIDIA's shader heap for larp.exe as read at the start: none if it
/// could not be read (no NVIDIA driver), else the profile's size in MiB
/// (none: the driver's default, 512).
static HEAP: Mutex<Option<Option<u32>>> = Mutex::new(None);

/// The shader heap as `larp run` read it at the start.
pub fn shader_heap_is(read: Option<Option<u32>>) {
    *HEAP.lock().unwrap_or_else(|e| e.into_inner()) = read;
}

pub(super) fn heap() -> Option<Option<u32>> {
    *HEAP.lock().unwrap_or_else(|e| e.into_inner())
}

/// The sizes `larp nv-profile` sets.
pub(super) const HEAPS: [u32; 2] = [1024, 2048];

/// The heap's size asked of `larp nv-profile` in this run, if any.
static ASKED: Mutex<Option<u32>> = Mutex::new(None);

pub(super) fn asked() -> Option<u32> {
    *ASKED.lock().unwrap_or_else(|e| e.into_inner())
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(
        hwnd: *mut std::ffi::c_void,
        verb: *const u16,
        file: *const u16,
        params: *const u16,
        dir: *const u16,
        show: i32,
    ) -> isize;
}

/// Runs `larp nv-profile --mb <mb>` as Administrator (Windows asks first)
/// for larp.exe and the title's executable. True if it was started.
#[cfg(windows)]
pub(super) fn set_heap(mb: u32) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let mut params = format!("nv-profile --mb {mb}");
    // `larp run <title exe> ...`: the title's executable by its name.
    if let Some(title) = std::env::args().nth(2).as_deref().and_then(|a| std::path::Path::new(a).file_name().map(|n| n.to_string_lossy().into_owned()))
        && title.to_ascii_lowercase().ends_with(".exe")
    {
        params.push_str(&format!(" --exe \"{title}\""));
    }
    let wide = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (verb, file, params) = (wide("runas"), wide(&exe.to_string_lossy()), wide(&params));
    // SAFETY: zero-ended strings that live through the call; no window.
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), params.as_ptr(), std::ptr::null(), 0) };
    let started = r > 32;
    if started {
        *ASKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(mb);
    }
    println!("settings       menu: shader heap {mb} MiB {}", if started { "asked as Administrator" } else { "not asked (refused)" });
    started
}

#[cfg(not(windows))]
pub(super) fn set_heap(_mb: u32) -> bool { false }
