use std::path::Path;

use anyhow::{Context, Result};

use crate::{Console, Unimplemented};

pub fn run(
    exe: &Path,
    unimplemented: Unimplemented,
    strict: bool,
    execute: bool,
    console: Option<Console>,
    stream_budget: Option<u64>,
    card_budget: Option<u64>,
    title_args: &[String],
) -> Result<()> {
    use std::sync::Arc;
    use larp_hle::{HleResolver, HostPolicy};
    use larp_loader::{BindReport, UnimplementedPolicy, WithTitleDlls};

    // A title that relaunched itself: the old process must be gone first.
    larp_hle::modules::lifecycle::wait_for_previous();
    #[cfg(windows)]
    if execute {
        // Read the effective profile; the host's existing startup path owns
        // any driver changes, so the F10 display does not write it again.
        let reading = crate::nvprofile::startup_heap(crate::nvprofile::own_path());
        larp_hle::settings::shader_heap_is(reading.map(|(mb, _)| mb));
    }
    let cfg = larp_core::Config::load()?;
    let original = std::fs::read(exe).with_context(|| format!("reading {}", exe.display()))?;
    let prepared = larp_loader::prepare(&original)?;
    let hash = prepared.original_hash.to_hex();
    match larp_game::identify(&hash) {
        Some(build) => println!("build          {} ({hash})", build.label),
        None => println!("build          unknown ({hash})"),
    }

    let images = cfg.cache_subdir("images")?;
    larp_hle::modules::d3d12x::use_shader_cache(cfg.cache_subdir("shaders")?);
    // Our replacement shaders, before the title starts.
    larp_hle::modules::d3d12x::shader_replace::open().map_err(anyhow::Error::msg)?;
    // DirectStorage's decoded results, beside the translations.
    larp_hle::modules::dstorage::use_cache(cfg.cache_subdir("dstorage")?);
    let image = larp_loader::load(&prepared, &images)?;
    // The title's watchdog is fed while a draw or dispatch waits for its
    // pipeline (`larp_gpu::pipeline`, "wait for every pipeline").
    if let Some(heartbeat) = larp_loader::watchdog_heartbeat(image.base(), &prepared.original_hash) {
        larp_hle::modules::d3d12x::feed_watchdog_at(heartbeat);
    }
    // The program is mapped from the copy `load` wrote: the file's bytes
    // and their patched copy are not read again, and were held for the
    // whole run (two blocks of 114.7 MB each for the title, in
    // physical memory: one run's memory map).
    drop(prepared);
    drop(original);
    larp_hle::runtime::set_main_image(image.base());
    larp_hle::runtime::set_image_path(image.base(), exe);
    larp_hle::modules::kernel::set_title_args(exe, title_args);
    println!(
        "mapped at      {:#x} (preferred {:#x})",
        image.base(),
        image.info().image_base
    );
    let resolver = HleResolver::new(if strict {
        HostPolicy::none()
    } else {
        HostPolicy::default()
    });
    let wanted = |dll: &str| title_dll(&resolver.host, dll);
    let title_dir = exe.parent().unwrap_or(Path::new("."));
    // A missing manifest leaves id 0 and no storage quota.
    let manifest =
        std::fs::read_to_string(title_dir.join("MicrosoftGame.config")).unwrap_or_default();
    let title = larp_hle::runtime::Title::from_manifest(&manifest);
    let storage = cfg.data_subdir(&format!("{:08X}/storage", title.id))?;
    println!(
        "title          {:08X}, storage {} ({} MB)",
        title.id,
        storage.display(),
        title.storage_bytes >> 20
    );
    // The console's fixed drives: the package as `G:`, temporary files `T:`.
    larp_hle::modules::files::mount_at('G', title_dir);
    let temp = cfg.data_subdir(&format!("{:08X}/temp", title.id))?;
    larp_hle::modules::files::mount_at('T', &temp);
    larp_hle::runtime::set_title(larp_hle::runtime::Title { storage, ..title });
    let chosen = larp_hle::settings::chosen_console(&larp_hle::runtime::title().settings_file());
    larp_hle::settings::console_from_command_line(console.is_some());
    larp_hle::console::set(match select_console(console, chosen) {
        Console::SeriesX => larp_hle::console::Console::SeriesX,
        Console::SeriesS => larp_hle::console::Console::SeriesS,
    });
    println!("console        {}", larp_hle::console::current().name());
    larp_hle::cardmem::ask(card_budget.map(|mb| mb << 20));
    let dlls = larp_loader::load_title_dlls(image.info(), title_dir, &images, &wanted)?;
    for (name, dll) in &dlls {
        println!("title dll      {name} at {:#x}", dll.base());
        larp_hle::runtime::set_image_path(dll.base(), &title_dir.join(name));
    }

    let policy = match unimplemented {
        Unimplemented::Trap => UnimplementedPolicy::Trap,
        Unimplemented::Zero => UnimplementedPolicy::ReturnZero,
    };
    let with_dlls = WithTitleDlls {
        inner: &resolver,
        dlls: &dlls,
    };
    let show = |name: &str, report: BindReport| {
        println!(
            "bound          {name}: {} hle, {} host, {} title, {} missing",
            report.hle,
            report.host,
            report.title,
            report.missing.len()
        );
        for m in &report.missing {
            println!("  missing      {}!{}", m.dll, m.symbol);
        }
    };
    for (name, dll) in &dlls {
        show(name, dll.bind_imports(&with_dlls, policy)?);
    }
    let exe_name = exe.file_name().unwrap_or_default().to_string_lossy();
    show(&exe_name, image.bind_imports(&with_dlls, policy)?);
    if !execute {
        println!("not executing (pass --execute to start the title)");
        return Ok(());
    }
    // Issue #121 / #96: prevent Windows display sleep and screensavers while playing
    // (especially on gamepad / cutscenes where no mouse/keyboard events arrive).
    struct SleepInhibitGuard;
    impl Drop for SleepInhibitGuard {
        fn drop(&mut self) {
            unsafe extern "system" {
                fn SetThreadExecutionState(es_flags: u32) -> u32;
            }
            const ES_CONTINUOUS: u32 = 0x8000_0000;
            // SAFETY: resets this thread's execution-state request on exit.
            unsafe {
                SetThreadExecutionState(ES_CONTINUOUS);
            }
        }
    }
    let _sleep_guard = {
        unsafe extern "system" {
            fn SetThreadExecutionState(es_flags: u32) -> u32;
        }
        const ES_CONTINUOUS: u32 = 0x8000_0000;
        const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
        const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;
        // SAFETY: Win32 kernel32 call with valid documented flags.
        unsafe {
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
        }
        SleepInhibitGuard
    };
    // On-screen button prompts (PC keyboard key caps, PlayStation, or stock Xbox):
    //   LARP_PROMPTS env var overrides; otherwise `Prompts` in `bindings.ini`
    //   (`auto` selects PC keyboard key caps whenever `bindings.ini` is active).
    {
        use larp_game::prompts::Style;
        use larp_hle::modules::gameinput::mnk::{self, PromptMode};
        let env_style = std::env::var("LARP_PROMPTS")
            .ok()
            .map(|s| s.trim().to_ascii_lowercase());
        enum SelectedPrompts {
            Auto,
            Fixed(Style),
            Off,
        }
        let selected = match env_style.as_deref() {
            Some("0" | "off" | "xbox" | "none") => SelectedPrompts::Off,
            Some("playstation" | "ps" | "dualsense") => SelectedPrompts::Fixed(Style::PlayStation),
            Some("keys" | "keycaps" | "keyboard" | "kb") => SelectedPrompts::Fixed(Style::KeyCaps),
            Some("auto") => SelectedPrompts::Auto,
            _ => match mnk::prompt_mode() {
                PromptMode::Auto => SelectedPrompts::Auto,
                PromptMode::Keys => SelectedPrompts::Fixed(Style::KeyCaps),
                PromptMode::PlayStation => SelectedPrompts::Fixed(Style::PlayStation),
                PromptMode::Xbox => SelectedPrompts::Off,
            },
        };
        if mnk::enabled() {
            larp_game::prompts::use_bound_keys_source(mnk::bound_keys);
        }
        if let Some(b) = larp_game::identify(&hash) {
            match selected {
                SelectedPrompts::Auto => {
                    let at_start = if larp_hle::modules::gameinput::playstation::connected() {
                        Some(Style::PlayStation)
                    } else if larp_hle::modules::gameinput::xinput_connected() {
                        None
                    } else if mnk::enabled() {
                        Some(Style::KeyCaps)
                    } else {
                        None
                    };
                    let pick: larp_game::prompts::hook::Pick = Box::new(move || {
                        use larp_hle::modules::gameinput::LastInput;
                        match larp_hle::modules::gameinput::last_input() {
                            None => at_start,
                            Some(LastInput::KeyboardMouse) => Some(Style::KeyCaps),
                            Some(LastInput::PlayStationPad) => Some(Style::PlayStation),
                            Some(LastInput::Pad) => None,
                        }
                    });
                    // SAFETY: image is mapped and no title threads run yet.
                    match unsafe {
                        larp_game::prompts::hook::install(
                            &image,
                            b.key_prompts,
                            vec![Style::KeyCaps, Style::PlayStation],
                            pick,
                        )
                    } {
                        Ok(()) => println!("prompts        live auto (KBM / PlayStation / Xbox): hook placed"),
                        Err(refused) => println!("prompts        live auto: {refused}"),
                    }
                }
                SelectedPrompts::Fixed(style) => {
                    let label = match style {
                        Style::PlayStation => "PlayStation symbols",
                        Style::KeyCaps => "Keyboard key caps",
                    };
                    let pick: larp_game::prompts::hook::Pick = Box::new(move || Some(style));
                    // SAFETY: image is mapped and no title threads run yet.
                    match unsafe {
                        larp_game::prompts::hook::install(&image, b.key_prompts, vec![style], pick)
                    } {
                        Ok(()) => println!("prompts        {label}: hook placed"),
                        Err(refused) => println!("prompts        {label}: {refused}"),
                    }
                }
                SelectedPrompts::Off => {}
            }
        }
    }
    // DualSense adaptive triggers, R2 notch, PS5 rumble curve, light bar and
    // USB haptics (ported from larpcity/larp #1525/#1380/#1672): hooks into
    // the title before it runs, and their release when `run` returns.
    larp_hle::modules::gameinput::install_dualsense_triggers();
    struct PadReleaseGuard;
    impl Drop for PadReleaseGuard {
        fn drop(&mut self) {
            larp_hle::modules::gameinput::shutdown();
        }
    }
    let _pad_release = PadReleaseGuard;
    // Which processors title threads run on, before anything starts one.
    larp_hle::modules::placement::start();
    // The settings file before the hooks that read it.
    larp_hle::settings::load(larp_hle::runtime::title().settings_file());
    larp_loader::report_crashes();
    larp_loader::log_crashes_to(temp.with_file_name("crashes.log"));
    larp_hle::modules::kernel::report_host_aborts();
    larp_hle::modules::kernel::save_pipelines_on_console_close();
    larp_hle::runtime::use_console_timers();
    // Every thread's stack when the title stops for good (the stall observer).
    larp_hle::modules::d3d12x::stacks_at_stall(larp_loader::dump_stacks);
    #[cfg(feature = "diagnostics")]
    diagnostics();
    // Before any hook: it aims the title's instructions at moved arrays, and a detour's copy of some would not follow.
    crate::subrender::recording_threads(&hash, image.base());
    bvh_builder(&image, &hash)?;
    crate::hooks::constant_uploads(&hash, image.base());
    crate::hooks::fence_wait(&hash, image.base());
    crate::hooks::capacities(&hash, image.base());
    // SAFETY: this is the mapped image for this hash, before the title runs.
    unsafe { crate::hooks::range_allocator(&hash, image.base()) };
    crate::pieces::install(&hash, image.base()).map_err(anyhow::Error::msg)?;
    crate::hooks::stream_pager(&hash, image.base(), stream_budget.map(|mb| mb << 20)).map_err(anyhow::Error::msg)?;
    crate::mips::install(&hash, image.base()).map_err(anyhow::Error::msg)?;
    crate::hooks::streamed_final(&hash, image.base());
    larp_hle::mouselook::install_for(&hash, image.base());
    larp_hle::vehicle::install_for(&hash, image.base());
    larp_hle::native_actions::install_for(&hash, image.base());
    crate::hooks::render_phases(&hash, image.base());
    crate::hooks::render_phases_create(&hash, image.base());
    crate::hooks::reflex(&hash, image.base());
    crate::hooks::global_tables(&hash, image.base());
    crate::hooks::descriptor_tables(&hash, image.base());
    crate::hooks::wcheap_final(&hash, image.base());
    let rr_at_start = dlss(&hash, &image)?;
    apply_denoiser_patches(&hash, image.base(), rr_at_start);
    crate::hooks::view_pool_free(&hash, image.base());
    crate::hooks::stream_band_choice(&hash, image.base());
    crate::hooks::settings(&hash, image.base());
    crate::hooks::first_person(&hash, image.base());
    crate::hooks::turn_limit(&hash, image.base());
    crate::hooks::population(&hash, image.base());
    crate::hooks::aim_vignette(&hash, image.base());
    crate::hooks::rain_height_range(&hash, image.base());
    crate::weather::install(&hash, image.base());
    crate::copyback::install(&hash, image.base()).map_err(anyhow::Error::msg)?;
    #[cfg(feature = "diagnostics")]
    crate::hooks::mip_counts(&hash, image.base());
    #[cfg(feature = "diagnostics")]
    crate::hooks::speech(&hash, image.base());
    crate::hooks::video_planes(&hash, image.base());
    crate::heap_events::heap_events(&hash, image.base());
    let late = LateDlls {
        host: resolver.host.clone(),
        title_dir: title_dir.to_owned(),
        cache_dir: images,
        policy,
        mapped: std::sync::Mutex::new(dlls.clone()),
        lock: LoaderLock::default(),
    };
    larp_hle::runtime::set_title_dll_loader(Box::new(move |file| {
        late.load(file, show).map_err(|e| format!("{e:#}"))
    }));
    // SAFETY: imports are bound; from here on we run title code.
    let main = unsafe { Arc::new(image).spawn_main(dlls, larp_hle::modules::placement::title_thread)? };
    let code = main
        .join()
        .map_err(|_| anyhow::anyhow!("title main thread panicked"))??;
    println!("title exited with {code}");
    Ok(())
}

fn select_console(command_line: Option<Console>, menu: Option<bool>) -> Console {
    command_line.unwrap_or(if menu == Some(true) { Console::SeriesS } else { Console::SeriesX })
}

/// Bound both CLI and saved menu budgets before they are converted to bytes.
pub(crate) fn parse_budget_mb(value: &str) -> Result<u64, String> {
    value.trim().parse::<u64>().ok().filter(|mb| (1..=1_048_576).contains(mb))
        .ok_or_else(|| "use a positive budget of at most 1048576 MB".to_owned())
}

fn saved_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().filter_map(|line| {
        let line = line.split([';', '#']).next()?.trim();
        if line.starts_with('[') { return None; }
        let (name, value) = line.split_once('=')?;
        (name.trim() == key).then(|| value.trim())
    }).last()
}

fn saved_resolution(text: &str) -> Option<String> {
    let (w, h) = larp_game::settings::output_choice(saved_value(text, "resolution")?)?;
    Some(format!("{w}x{h}"))
}

const MENU_VARIABLES: &[(&str, &str)] = &[
    ("controls", "LARP_MNK"),
    ("prompts", "LARP_PROMPTS"),
    ("ds_triggers", "LARP_DS_TRIGGERS"),
    ("fg_backend", "LARP_FG_BACKEND"),
    ("perf_overlay", "LARP_PERF_OVERLAY"),
];

fn start_value(key: &str, value: &str) -> Option<&'static str> {
    match (key, value.trim().to_ascii_lowercase().as_str()) {
        ("controls", "mnk") => Some("1"),
        ("controls", "pad") => Some("0"),
        ("prompts", "xbox") => Some("xbox"),
        ("prompts", "playstation") => Some("playstation"),
        ("prompts", "keys") => Some("keys"),
        ("ds_triggers" | "perf_overlay", "0") => Some("0"),
        ("ds_triggers" | "perf_overlay", "1") => Some("1"),
        ("perf_overlay", "mini" | "small" | "simple") => Some("mini"),
        ("fg_backend", "fsr") => Some("fsr"),
        ("fg_backend", "streamline" | "ngx") => Some("streamline"),
        ("fg_backend", "xefg") => Some("xefg"),
        _ => None,
    }
}

fn start_environment(
    mut value: impl FnMut(&str) -> Option<String>,
    overridden: impl Fn(&str) -> bool,
) -> Vec<(&'static str, &'static str)> {
    MENU_VARIABLES.iter().filter_map(|&(key, var)| {
        if overridden(var) { return None; }
        Some((var, start_value(key, &value(key)?)?))
    }).collect()
}

fn mfg_runtime(runtime: &Path) -> Option<std::path::PathBuf> {
    let path = runtime.join("mfg").join("MFGUnlocker.dll");
    std::fs::metadata(&path).ok().filter(|meta| meta.is_file() && meta.len() > 0).map(|_| path)
}

fn menu_environment_is_current(current: Option<&std::ffi::OsStr>, value: &std::ffi::OsStr) -> bool {
    current == Some(value)
}

/// Menu-written values are removed only while they still equal what we wrote;
/// an explicit environment change remains in control of the next start.
static MENU_ENV: std::sync::Mutex<Vec<(&'static str, std::ffi::OsString)>> = std::sync::Mutex::new(Vec::new());

fn clear_menu_environment() {
    for (var, value) in MENU_ENV.lock().unwrap_or_else(|error| error.into_inner()).drain(..) {
        let current = std::env::var_os(var);
        if menu_environment_is_current(current.as_deref(), &value) {
            // SAFETY: startup on Windows, whose environment operations hold
            // the standard library's internal process environment lock.
            unsafe { std::env::remove_var(var) };
        }
    }
    larp_hle::settings::clear_by_menu();
}

fn set_menu_environment(var: &'static str, value: impl Into<std::ffi::OsString>) {
    let value = value.into();
    // SAFETY: startup on Windows, before the title or graphics runtime reads
    // the selected values; the standard library also holds its environment lock.
    unsafe { std::env::set_var(var, &value) };
    MENU_ENV.lock().unwrap_or_else(|error| error.into_inner()).push((var, value));
    larp_hle::settings::set_by_menu(var);
}

/// Read the original F10 startup choices before mods and the title start.
/// Explicit environment variables and CLI budgets keep precedence.
pub fn menu_choices(exe: &Path, stream: Option<u64>, card: Option<u64>) -> Result<(Option<u64>, Option<u64>)> {
    clear_menu_environment();
    let cfg = larp_core::Config::load()?;
    let title_dir = exe.parent().unwrap_or(Path::new("."));
    let manifest = std::fs::read_to_string(title_dir.join("MicrosoftGame.config")).unwrap_or_default();
    let title = larp_hle::runtime::Title::from_manifest(&manifest);
    let settings = cfg.data_subdir(&format!("{:08X}/storage", title.id))?.with_file_name("settings.ini");
    let value = |key: &str| larp_hle::settings::menu_value(&settings, key);
    for (var, selected) in start_environment(value, |var| std::env::var_os(var).is_some()) {
        set_menu_environment(var, selected);
    }
    if std::env::var_os("LARP_MFG_UNLOCKER").is_none()
        && value("mfg_unlocker").is_some_and(|value| value.trim() == "1")
    {
        let runtime = std::env::current_exe()?.parent().unwrap_or(Path::new(".")).to_owned();
        if let Some(path) = mfg_runtime(&runtime) {
            set_menu_environment("LARP_MFG_UNLOCKER", path.into_os_string());
        } else {
            tracing::warn!("F10: MFG Unlocker runtime missing; continuing without the unlocker");
        }
    }
    // The any-size mod must see this value before it is loaded. Registering
    // its menu source also keeps F10 from treating its own choice as fixed.
    if std::env::var_os("LARP_RESOLUTION").is_none()
        && let Some(resolution) = saved_resolution(&std::fs::read_to_string(&settings).unwrap_or_default())
    {
        set_menu_environment("LARP_RESOLUTION", resolution);
    }
    let budget = |key: &str| value(key).and_then(|value| parse_budget_mb(&value).ok());
    Ok((stream.or_else(|| budget("stream_budget")), card.or_else(|| budget("card_budget"))))
}

#[cfg(test)]
mod startup_tests {
    use super::*;

    #[test]
    fn explicit_console_wins_and_the_saved_console_has_the_original_default() {
        assert!(matches!(select_console(Some(Console::SeriesX), Some(true)), Console::SeriesX));
        assert!(matches!(select_console(Some(Console::SeriesS), Some(false)), Console::SeriesS));
        assert!(matches!(select_console(None, Some(true)), Console::SeriesS));
        assert!(matches!(select_console(None, None), Console::SeriesX));
    }

    #[test]
    fn menu_controls_and_retired_ngx_map_to_vodka_without_overriding_explicit_environment() {
        let picks = |key: &str| Some(match key {
            "controls" => "mnk", "fg_backend" => "ngx", "perf_overlay" => "mini", _ => "auto",
        }.to_owned());
        let env = start_environment(picks, |var| var == "LARP_PERF_OVERLAY");
        assert_eq!(env, vec![("LARP_MNK", "1"), ("LARP_FG_BACKEND", "streamline")]);
        assert_eq!(start_value("controls", "pad"), Some("0"));
        assert_eq!(start_value("fg_backend", "fsr"), Some("fsr"));
        assert_eq!(start_value("fg_backend", "xefg"), Some("xefg"));
        assert_eq!(start_value("perf_overlay", "mini"), Some("mini"));
    }

    #[test]
    fn saved_trigger_choice_applies_unless_the_launcher_explicitly_overrides_it() {
        for choice in ["0", "1"] {
            let picks = |key: &str| (key == "ds_triggers").then(|| choice.to_owned());
            assert_eq!(start_environment(picks, |_| false), [("LARP_DS_TRIGGERS", start_value("ds_triggers", choice).unwrap())]);
            assert!(start_environment(picks, |key| key == "LARP_DS_TRIGGERS").is_empty());
        }
    }

    #[test]
    fn saved_resolution_uses_the_last_entry_and_rejects_invalid_sizes() {
        assert_eq!(saved_resolution("[picture]\nresolution = 1920x1080\nresolution = 2560x1600 ; saved\n"), Some("2560x1600".to_owned()));
        for value in ["default", "0x0", "broken"] {
            assert_eq!(saved_resolution(&format!("resolution = {value}\n")), None);
        }
    }

    #[test]
    fn menu_cleanup_preserves_an_explicit_replacement() {
        use std::ffi::OsStr;
        assert!(menu_environment_is_current(Some(OsStr::new("1")), OsStr::new("1")));
        assert!(!menu_environment_is_current(Some(OsStr::new("0")), OsStr::new("1")));
        assert!(!menu_environment_is_current(None, OsStr::new("1")));
    }

    #[test]
    fn saved_budgets_are_positive_and_do_not_overflow_byte_conversion() {
        assert_eq!(parse_budget_mb(" 4096 "), Ok(4096));
        assert_eq!(parse_budget_mb("1048576"), Ok(1_048_576));
        for value in ["0", "-1", "1048577", "18446744073709551615"] {
            assert!(parse_budget_mb(value).is_err());
        }
    }
}

/// The title's calls into the console's ray-tracing structure builder
/// (`XboxBvhBuilder.dll`) go to `larp_gpu::bvh`, which answers the prebuild with the host's
/// sizes and the build, rehydrate and copy calls with host structures alone (the prebuild with
/// the DLL's own when the host has no ray tracing), and the title's structure memory is the
/// layer's buffers (`crate::hooks::bvh_memory`). Only if all four imports are there and both
/// memory functions are detoured; else no import is touched (a detour placed runs the function
/// as it was), and nothing builds the title's structures.
fn bvh_builder(image: &larp_loader::LoadedImage, hash: &str) -> Result<()> {
    use larp_hle::bvh;
    const DLL: &str = "xboxbvhbuilder";
    const PREBUILD: &str = "?GetRaytracingAccelerationStructurePrebuildInfo@XboxBvhBuilder@@";
    let imports = [
        (PREBUILD, bvh::prebuild as *const () as usize),
        ("?BuildRaytracingAccelerationStructureBatched2X@XboxBvhBuilder@@", bvh::build as *const () as usize),
        ("?RehydrateRaytracingAccelerationStructureBatched2X@XboxBvhBuilder@@", bvh::rehydrate as *const () as usize),
        ("?CopyRaytracingAccelerationStructure@XboxBvhBuilder@@", bvh::copy as *const () as usize),
    ];
    // All four first: one missing, or bound to nothing (the prebuild's is called without host
    // ray tracing), leaves every slot as it was.
    let bound = |symbol: &str| image.bound_import(DLL, symbol).is_some_and(|(_, at)| at != 0);
    if let Some((missing, _)) = imports.iter().find(|(symbol, _)| !bound(symbol)) {
        tracing::warn!("hook: none for the ray-tracing structure builder: no bound import {missing}");
        return Ok(());
    }
    if !crate::hooks::bvh_memory(hash, image.base()) {
        tracing::warn!("hook: none for the ray-tracing structure builder: its structure memory's functions are not detoured");
        return Ok(());
    }
    let mut console_prebuild = 0;
    for (symbol, entry) in imports {
        let original = image.hook_import(DLL, symbol, entry)?;
        if symbol == PREBUILD {
            console_prebuild = original.unwrap_or(0);
        }
        tracing::debug!("hook: {symbol} (host ray tracing)");
    }
    bvh::now_hooked(console_prebuild);
    Ok(())
}

/// Unless `LARP_UPSCALER=off`: the title's FidelityFX upscaler is answered
/// by DLSS or FSR (`larp_gpu::dlss`, `larp_gpu::fsr`): the four
/// FidelityFX imports go to the layer and the title's upscaler pick is
/// detoured to the FidelityFX path. Everything is checked first (the build's
/// hooks, the imports, NGX and AMD's runtime on the host device); each of
/// the two missing is said, and with neither the title is left as it is.
fn dlss(hash: &str, image: &larp_loader::LoadedImage) -> Result<bool> {
    use larp_hle::dlss;
    let mode = larp_game::hooks::hooks(hash).and_then(|h| h.upscaler_mode);
    if !dlss::wanted() {
        if let Some(mode) = mode {
            crate::hooks::upscaler_fallback(image.base(), &mode);
        }
        return Ok(false);
    }
    let not_used = |why: &str| {
        println!("dlss           not used: {why}");
        dlss::not_used(why);
    };
    const DLL: &str = "amd_fidelityfx_loader_xbox";
    let Some(mode) = mode else {
        not_used("no hooks for this build (the upscaler's pick)");
        return Ok(false);
    };
    let imports = [
        ("ffxCreateContext", dlss::create_context as *const () as usize),
        ("ffxDestroyContext", dlss::destroy_context as *const () as usize),
        ("ffxDispatch", dlss::dispatch as *const () as usize),
        ("ffxQuery", dlss::query as *const () as usize),
    ];
    if let Some((missing, _)) = imports.iter().find(|(symbol, _)| image.bound_import(DLL, symbol).is_none()) {
        not_used(&format!("no import {missing}"));
        return Ok(false);
    }
    // Each upscaler readied by itself: one missing leaves the other.
    let mut ready = false;
    for (upscaler, name, prepared) in [
        (dlss::DLSS, "DLSS", dlss::prepare()),
        (dlss::FSR, "FSR", larp_hle::fsr::prepare()),
        (dlss::XESS, "XeSS", larp_hle::xess::prepare()),
    ] {
        match prepared {
            Ok(line) => {
                println!("dlss           {name}: {line}");
                ready = true;
            }
            Err(why) => {
                println!("dlss           {name} not there: {why}");
                dlss::missing(upscaler, &why);
            }
        }
    }
    if !ready {
        crate::hooks::upscaler_fallback(image.base(), &mode);
        not_used("none of DLSS, FSR and XeSS is there");
        return Ok(false);
    }
    // The imports first: only the FidelityFX path calls them, and it is not
    // taken until the pick is detoured. The console's FidelityFX code is
    // never called.
    for (symbol, entry) in imports {
        image.hook_import(DLL, symbol, entry)?;
        tracing::debug!("hook: {symbol} (LARP_UPSCALER)");
    }
    let hooked = crate::hooks::upscaler_mode(image.base(), &mode);
    if hooked {
        // Frame generation goes by the upscaler dispatch's inputs.
        crate::hooks::camera_source(hash, image.base());
        // Each generator's answer: DLSS's where Streamline is set up,
        // AMD's where its runtime loads (`larp_hle::ffx::prepare`).
        for line in larp_hle::dlssfg::prepare() {
            println!("dlss           {line}");
        }
    }
    Ok(hooked && dlss::rr_at_start() && larp_hle::rr::asked())
}

fn apply_denoiser_patches(hash: &str, base: usize, _rr_active: bool) {
    let Some(build) = larp_game::identify(hash) else {
        return;
    };
    let setting = std::env::var("LARP_TITLE_DENOISERS").unwrap_or_default();
    let setting = setting.trim();
    // Keep the title's reflection & shadow denoisers intact by default even
    // when Ray Reconstruction is active: disabling the reflection spatial
    // filters causes car-window red/salmon reflection artifacts and up to
    // 16-34% reflective-scene GPU regressions (PR #930 A/B). Explicit opt-in
    // remains available via `LARP_TITLE_DENOISERS=0` or `=reflections`.
    let (why, lists): (&str, &[&[larp_game::CodePatch]]) = if setting == "0" {
        ("LARP_TITLE_DENOISERS=0", &[build.denoiser_filters, build.denoiser_histories])
    } else if setting.eq_ignore_ascii_case("reflections") {
        ("LARP_TITLE_DENOISERS=reflections", &[build.denoiser_filters])
    } else {
        ("", &[])
    };
    let mut patched = 0usize;
    for list in lists {
        for p in *list {
            // SAFETY: checked `expect` bytes inside the mapped title image before title threads start.
            match unsafe { larp_loader::patch(base + p.rva, p.expect, p.write) } {
                Ok(()) => patched += 1,
                Err(e) => tracing::warn!(patch = p.name, rva = format_args!("{:#x}", p.rva), "{why}: denoiser patch skipped: {e}"),
            }
        }
    }
    if patched > 0 {
        println!("dlss           {why}: patched {patched} title denoiser site(s)");
    }
}

/// The debugging aids (README): scheduled stack dumps.
#[cfg(feature = "diagnostics")]
fn diagnostics() {
    larp_loader::dump_stacks_on_schedule();
    larp_hle::modules::audio::timing_probe();
}

/// DLLs the host or our runtime provide are never taken from the title.
fn title_dll(host: &larp_hle::HostPolicy, dll: &str) -> bool {
    !host.allows(dll) && !larp_hle::registry().iter().any(|m| m.serves(dll))
}

/// Title DLLs the title loads itself (`LoadLibrary`) that nothing imports,
/// e.g. The title's upscaler behind its FidelityFX loader.
struct LateDlls {
    host: larp_hle::HostPolicy,
    title_dir: std::path::PathBuf,
    cache_dir: std::path::PathBuf,
    policy: larp_loader::UnimplementedPolicy,
    /// Every title DLL mapped so far, to bind new ones against.
    mapped: std::sync::Mutex<Vec<(String, larp_loader::LoadedImage)>>,
    lock: LoaderLock,
}

impl LateDlls {
    /// Every `LoadLibrary` of the title comes here first. Returns a title
    /// image called `file`, mapping it and the title DLLs it needs first,
    /// binding them and running their `DllMain` on the calling thread, as
    /// the Windows loader would; `None` if `file` is no title image.
    fn load(
        &self,
        file: &str,
        show: impl Fn(&str, larp_loader::BindReport),
    ) -> Result<Option<usize>> {
        use larp_hle::runtime::{forget_image, image_named, set_image_path};
        // Waits while another thread initialises a DLL; a `DllMain` that
        // loads another DLL re-enters.
        self.lock.hold(|| {
            if let Some(base) = image_named(file) {
                return Ok(Some(base));
            }
            let new = {
                let mut mapped = self.mapped.lock().unwrap_or_else(|e| e.into_inner());
                let wanted = |dll: &str| title_dll(&self.host, dll) && image_named(dll).is_none();
                let new = larp_loader::load_title_dll(
                    file,
                    &self.title_dir,
                    &self.cache_dir,
                    &wanted,
                )?;
                let hle = larp_hle::HleResolver::new(self.host.clone());
                let old = larp_loader::WithTitleDlls {
                    inner: &hle,
                    dlls: &mapped,
                };
                let resolver = larp_loader::WithTitleDlls {
                    inner: &old,
                    dlls: &new,
                };
                for (name, dll) in &new {
                    println!(
                        "title dll      {name} at {:#x} (loaded by the title)",
                        dll.base()
                    );
                    show(name, dll.bind_imports(&resolver, self.policy)?);
                    set_image_path(dll.base(), &self.title_dir.join(name));
                }
                // Visible before their `DllMain`s run, which may load more.
                mapped.extend(new.iter().cloned());
                new
            };
            let failed = new.iter().enumerate().find_map(|(i, (name, dll))| {
                // SAFETY: bound above, dependencies attached first.
                let attached = unsafe { dll.attach() };
                attached
                    .err()
                    .map(|e| (i, e.context(format!("attaching {name}"))))
            });
            let Some((i, error)) = failed else {
                return Ok(new.last().map(|(_, dll)| dll.base()));
            };
            // As `LoadLibrary` does when a `DllMain` fails: detach what this
            // load attached (the failed one too) and unmap all of it.
            let bases: Vec<_> = new.iter().map(|(_, d)| d.base()).collect();
            self.mapped
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|(_, d)| !bases.contains(&d.base()));
            for (_, done) in new[..=i].iter().rev() {
                // SAFETY: attached (or failing to) on this thread just now.
                unsafe { done.detach() };
            }
            for (_, dll) in new {
                forget_image(dll.base());
                // SAFETY: detached, and no title code holds it yet.
                unsafe { dll.unload() };
            }
            Err(error)
        })
    }
}

/// The Windows loader lock's shape: one thread at a time, re-entered by
/// the thread that holds it.
#[derive(Default)]
struct LoaderLock {
    owner: std::sync::Mutex<(Option<std::thread::ThreadId>, usize)>,
    free: std::sync::Condvar,
}

impl LoaderLock {
    fn hold<T>(&self, f: impl FnOnce() -> T) -> T {
        let me = std::thread::current().id();
        let lock = || self.owner.lock().unwrap_or_else(|e| e.into_inner());
        {
            let mut owner = lock();
            while owner.0.is_some_and(|o| o != me) {
                owner = self.free.wait(owner).unwrap_or_else(|e| e.into_inner());
            }
            *owner = (Some(me), owner.1 + 1);
        }
        let result = f();
        let mut owner = lock();
        owner.1 -= 1;
        if owner.1 == 0 {
            owner.0 = None;
            self.free.notify_one();
        }
        result
    }
}
