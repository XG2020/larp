//! `vodka nv-profile`: NVIDIA's shader heap for the game, through the driver's own profiles.
//!
//! Ported from Darner (`nvprofile.rs`, GPL-3.0-or-later).
//! The driver keeps the compiled code of every pipeline in a heap of 512 MiB by default.
//! Setting `0x001ABC0F` to 1024 or 2048 MiB prevents `0x887A0005` (`-2005270523`) Device Lost
//! crashes without needing NVIDIA Profile Inspector manually.

use std::ffi::c_void;

use anyhow::{Context, Result, bail};

/// The driver setting: the size of the shader heap, in bytes (a DWORD).
pub const SHADER_HEAP_SETTING: u32 = 0x001A_BC0F;
/// Our profile's name.
pub const PROFILE: &str = "Vodka (shader heap)";
/// The sizes offered, MiB.
pub const SIZES_MB: [u32; 2] = [1024, 2048];
const LARP_EXE: &str = "vodka.exe";

const UNICODE_LEN: usize = 2048;
type Unicode = [u16; UNICODE_LEN];

const OK: i32 = 0;
const SETTING_NOT_FOUND: i32 = -160;
const PROFILE_NOT_FOUND: i32 = -163;
const EXECUTABLE_NOT_FOUND: i32 = -166;
const INVALID_USER_PRIVILEGE: i32 = -137;

const fn version<T>(v: u32) -> u32 {
    size_of::<T>() as u32 | (v << 16)
}

#[repr(C)]
struct Profile {
    version: u32,
    name: Unicode,
    gpu_support: u32,
    is_predefined: u32,
    num_apps: u32,
    num_settings: u32,
}

#[repr(C)]
struct Application {
    version: u32,
    is_predefined: u32,
    app_name: Unicode,
    friendly_name: Unicode,
    launcher: Unicode,
}

#[repr(C)]
struct Setting {
    version: u32,
    name: Unicode,
    id: u32,
    kind: u32,
    location: u32,
    is_current_predefined: u32,
    is_predefined_valid: u32,
    predefined: [u8; 4100],
    current: [u8; 4100],
}

const _: () = assert!(size_of::<Profile>() == 4116);
const _: () = assert!(size_of::<Application>() == 12296);
const _: () = assert!(size_of::<Setting>() == 12320);

fn unicode(s: &str) -> Box<Unicode> {
    let mut out = Box::new([0u16; UNICODE_LEN]);
    for (slot, unit) in out.iter_mut().take(UNICODE_LEN - 1).zip(s.encode_utf16()) {
        *slot = unit;
    }
    out
}

fn from_unicode(s: &Unicode) -> String {
    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..end])
}

fn zeroed<T>() -> Box<T> {
    // SAFETY: every structure here is plain integers and arrays of them; all zero is valid.
    unsafe { Box::new(std::mem::zeroed()) }
}

pub fn bytes_of(mb: u32) -> u32 {
    mb << 20
}

pub fn exe_names(own: Option<&str>, extra: &[String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let candidates = std::iter::once(LARP_EXE)
        .chain(own)
        .chain(extra.iter().map(String::as_str));
    for name in candidates {
        let name = name.rsplit(['\\', '/']).next().unwrap_or(name).trim();
        if name.is_empty() {
            continue;
        }
        let name = if name.to_ascii_lowercase().ends_with(".exe") {
            name.to_owned()
        } else {
            format!("{name}.exe")
        };
        if !names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            names.push(name);
        }
    }
    names
}

/// An absolute DOS or UNC path asks NvAPI for the profile used at launch.
/// The driver takes a NUL-terminated Unicode key without a Win32 device prefix.
fn lookup_name(exe: &str) -> Result<String> {
    use std::path::{Component, Path, Prefix};

    let mut name = exe.replace('/', "\\");
    if name.starts_with(r"\\?\") && name.split('\\').any(|part| part.ends_with(['.', ' '])) {
        bail!("stripping the verbatim prefix would change the executable path");
    }
    let path = Path::new(&name);
    match path.components().next() {
        Some(Component::Prefix(prefix)) if path.is_absolute() => match prefix.kind() {
            Prefix::VerbatimDisk(_) => name.replace_range(..4, ""),
            Prefix::VerbatimUNC(_, _) => name.replace_range(..8, r"\\"),
            Prefix::Disk(_) | Prefix::UNC(_, _) => (),
            _ => bail!("not a DOS or UNC executable path"),
        },
        Some(Component::Normal(_)) if !name.contains(['\\', ':']) => {
            if !name.to_ascii_lowercase().ends_with(".exe") {
                name.push_str(".exe");
            }
        }
        _ => bail!("use a full executable path or a bare executable name"),
    }
    if name.contains('\0') || name.encode_utf16().count() >= UNICODE_LEN {
        bail!("executable name does not fit the driver's {UNICODE_LEN}-unit NUL-terminated string");
    }
    Ok(name)
}

pub fn own_path() -> Result<String> {
    let path = std::env::current_exe()?;
    lookup_name(
        path.to_str()
            .context("executable path is not valid Unicode")?,
    )
}

fn status_names(own: String, extra: &[String]) -> Result<Vec<String>> {
    let has_canonical_name = own
        .rsplit('\\')
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case(LARP_EXE));
    let mut names = vec![own];
    if !has_canonical_name {
        names.push(LARP_EXE.to_owned());
    }
    for exe in extra
        .iter()
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
    {
        let name = lookup_name(exe)?;
        if !names
            .iter()
            .any(|previous| previous.eq_ignore_ascii_case(&name))
        {
            names.push(name);
        }
    }
    Ok(names)
}

type Session = *mut c_void;
type Handle = *mut c_void;

struct MatchedApp {
    profile: Handle,
    name: String,
}

/// Compare the effective profile with the basename registered by the write command.
fn effective_application(
    exe: &str,
    mut find: impl FnMut(&str) -> Result<Option<MatchedApp>>,
) -> Result<(Option<MatchedApp>, bool)> {
    let app = find(exe)?;
    let basename_can_set = exe.rsplit_once('\\').is_none_or(|(_, basename)| {
        find(basename).is_ok_and(|other| {
            other.map(|other| other.profile) == app.as_ref().map(|app| app.profile)
        })
    });
    Ok((app, basename_can_set))
}

struct Api {
    create_session: unsafe extern "C" fn(*mut Session) -> i32,
    destroy_session: unsafe extern "C" fn(Session) -> i32,
    load_settings: unsafe extern "C" fn(Session) -> i32,
    save_settings: unsafe extern "C" fn(Session) -> i32,
    find_profile: unsafe extern "C" fn(Session, *const u16, *mut Handle) -> i32,
    create_profile: unsafe extern "C" fn(Session, *mut Profile, *mut Handle) -> i32,
    delete_profile: unsafe extern "C" fn(Session, Handle) -> i32,
    create_application: unsafe extern "C" fn(Session, Handle, *mut Application) -> i32,
    find_application:
        unsafe extern "C" fn(Session, *const u16, *mut Handle, *mut Application) -> i32,
    set_setting: unsafe extern "C" fn(Session, Handle, *mut Setting) -> i32,
    get_setting: unsafe extern "C" fn(Session, Handle, u32, *mut Setting) -> i32,
    get_profile_info: unsafe extern "C" fn(Session, Handle, *mut Profile) -> i32,
}

impl Api {
    fn load() -> Result<Self> {
        use windows_sys::Win32::System::LibraryLoader::{
            GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
        };
        let name: Vec<u16> = "nvapi64.dll\0".encode_utf16().collect();
        let module = unsafe {
            LoadLibraryExW(
                name.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if module.is_null() {
            bail!("nvapi64.dll is not on this PC: no NVIDIA driver, nothing to do");
        }
        let query = unsafe { GetProcAddress(module, c"nvapi_QueryInterface".as_ptr().cast()) }
            .context("nvapi64.dll has no nvapi_QueryInterface")?;
        let query: unsafe extern "C" fn(u32) -> *mut c_void = unsafe { std::mem::transmute(query) };
        let get = |id: u32, what: &str| -> Result<*mut c_void> {
            let f = unsafe { query(id) };
            if f.is_null() {
                bail!("this NVIDIA driver does not give {what}")
            } else {
                Ok(f)
            }
        };
        let initialize = get(0x0150_E828, "NvAPI_Initialize")?;
        let status = unsafe {
            std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> i32>(initialize)()
        };
        if status != OK {
            bail!("NvAPI_Initialize failed ({status}): no NVIDIA card in use?");
        }
        unsafe {
            Ok(Self {
                create_session: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(*mut Session) -> i32,
                >(get(0x0694_D52E, "NvAPI_DRS_CreateSession")?),
                destroy_session: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(Session) -> i32,
                >(get(0xDAD9_CFF8, "NvAPI_DRS_DestroySession")?),
                load_settings: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(Session) -> i32,
                >(get(0x375D_BD6B, "NvAPI_DRS_LoadSettings")?),
                save_settings: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(Session) -> i32,
                >(get(0xFCBC_7E14, "NvAPI_DRS_SaveSettings")?),
                find_profile: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(Session, *const u16, *mut Handle) -> i32,
                >(get(0x7E4A_9A0B, "NvAPI_DRS_FindProfileByName")?),
                create_profile: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(Session, *mut Profile, *mut Handle) -> i32,
                >(get(0xCC17_6068, "NvAPI_DRS_CreateProfile")?),
                delete_profile: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(Session, Handle) -> i32,
                >(get(0x1709_3206, "NvAPI_DRS_DeleteProfile")?),
                create_application: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(Session, Handle, *mut Application) -> i32,
                >(get(
                    0x4347_A9DE,
                    "NvAPI_DRS_CreateApplication",
                )?),
                find_application: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(Session, *const u16, *mut Handle, *mut Application) -> i32,
                >(get(
                    0xEEE5_66B2,
                    "NvAPI_DRS_FindApplicationByName",
                )?),
                set_setting: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(Session, Handle, *mut Setting) -> i32,
                >(get(0x577D_D202, "NvAPI_DRS_SetSetting")?),
                get_setting: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(Session, Handle, u32, *mut Setting) -> i32,
                >(get(0x73BF_8338, "NvAPI_DRS_GetSetting")?),
                get_profile_info: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(Session, Handle, *mut Profile) -> i32,
                >(get(0x61CD_6FD6, "NvAPI_DRS_GetProfileInfo")?),
            })
        }
    }
}

struct Drs {
    api: Api,
    session: Session,
}

impl Drs {
    fn open() -> Result<Self> {
        let api = Api::load()?;
        let mut session: Session = std::ptr::null_mut();
        let status = unsafe { (api.create_session)(&mut session) };
        if status != OK {
            bail!("NvAPI_DRS_CreateSession failed ({status})");
        }
        let drs = Self { api, session };
        let status = unsafe { (drs.api.load_settings)(drs.session) };
        if status != OK {
            bail!("NvAPI_DRS_LoadSettings failed ({status})");
        }
        Ok(drs)
    }

    fn find_profile(&self, name: &str) -> Result<Option<Handle>> {
        let name = unicode(name);
        let mut handle: Handle = std::ptr::null_mut();
        match unsafe { (self.api.find_profile)(self.session, name.as_ptr(), &mut handle) } {
            OK => Ok(Some(handle)),
            PROFILE_NOT_FOUND => Ok(None),
            status => bail!("NvAPI_DRS_FindProfileByName failed ({status})"),
        }
    }

    fn application(&self, exe: &str) -> Result<Option<MatchedApp>> {
        let name = unicode(exe);
        let mut handle: Handle = std::ptr::null_mut();
        let mut app = zeroed::<Application>();
        app.version = version::<Application>(1);
        match unsafe {
            (self.api.find_application)(self.session, name.as_ptr(), &mut handle, &mut *app)
        } {
            OK => Ok(Some(MatchedApp {
                profile: handle,
                name: from_unicode(&app.app_name),
            })),
            EXECUTABLE_NOT_FOUND => Ok(None),
            status => bail!("NvAPI_DRS_FindApplicationByName({exe}) failed ({status})"),
        }
    }

    fn profile_of(&self, exe: &str) -> Result<Option<(Handle, String)>> {
        self.application(exe)?
            .map(|app| Ok((app.profile, self.profile_name(app.profile)?)))
            .transpose()
    }

    fn application_heap(&self, app: Option<&MatchedApp>) -> Result<Option<u32>> {
        app.map_or(Ok(None), |app| self.heap(app.profile))
    }

    fn profile_name(&self, handle: Handle) -> Result<String> {
        let mut info = zeroed::<Profile>();
        info.version = version::<Profile>(1);
        let status = unsafe { (self.api.get_profile_info)(self.session, handle, &mut *info) };
        if status != OK {
            bail!("NvAPI_DRS_GetProfileInfo failed ({status})");
        }
        Ok(from_unicode(&info.name))
    }

    fn heap(&self, profile: Handle) -> Result<Option<u32>> {
        let mut setting = zeroed::<Setting>();
        setting.version = version::<Setting>(1);
        match unsafe {
            (self.api.get_setting)(self.session, profile, SHADER_HEAP_SETTING, &mut *setting)
        } {
            OK => Ok(Some(u32::from_le_bytes(
                setting.current[..4].try_into().expect("4 bytes"),
            ))),
            SETTING_NOT_FOUND => Ok(None),
            status => bail!("NvAPI_DRS_GetSetting failed ({status})"),
        }
    }

    fn set_heap(&self, profile: Handle, bytes: u32) -> Result<()> {
        let mut setting = zeroed::<Setting>();
        setting.version = version::<Setting>(1);
        setting.id = SHADER_HEAP_SETTING;
        setting.kind = 0; // NVDRS_DWORD_TYPE
        setting.current[..4].copy_from_slice(&bytes.to_le_bytes());
        let status = unsafe { (self.api.set_setting)(self.session, profile, &mut *setting) };
        if status != OK {
            bail!("NvAPI_DRS_SetSetting failed ({status})");
        }
        Ok(())
    }

    fn create_profile(&self, name: &str) -> Result<Handle> {
        let mut profile = zeroed::<Profile>();
        profile.version = version::<Profile>(1);
        profile.name = *unicode(name);
        let mut handle: Handle = std::ptr::null_mut();
        let status = unsafe { (self.api.create_profile)(self.session, &mut *profile, &mut handle) };
        if status != OK {
            bail!("NvAPI_DRS_CreateProfile failed ({status})");
        }
        Ok(handle)
    }

    fn add_app(&self, profile: Handle, exe: &str) -> Result<()> {
        let mut app = zeroed::<Application>();
        app.version = version::<Application>(1);
        app.app_name = *unicode(exe);
        app.friendly_name = *unicode(exe);
        let status = unsafe { (self.api.create_application)(self.session, profile, &mut *app) };
        if status != OK {
            bail!("NvAPI_DRS_CreateApplication({exe}) failed ({status})");
        }
        Ok(())
    }

    fn delete_profile(&self, profile: Handle) -> Result<()> {
        let status = unsafe { (self.api.delete_profile)(self.session, profile) };
        if status != OK {
            bail!("NvAPI_DRS_DeleteProfile failed ({status})");
        }
        Ok(())
    }

    fn save(&self) -> Result<()> {
        match unsafe { (self.api.save_settings)(self.session) } {
            OK => Ok(()),
            INVALID_USER_PRIVILEGE => {
                bail!(
                    "the driver refused to save: run this from an administrator prompt (right-click Terminal or PowerShell, Run as administrator)"
                )
            }
            status => bail!("NvAPI_DRS_SaveSettings failed ({status})"),
        }
    }
}

impl Drop for Drs {
    fn drop(&mut self) {
        unsafe { (self.api.destroy_session)(self.session) };
    }
}

/// Round the driver's byte count to the nearest whole MiB for integer callers.
fn heap_mib(bytes: u32) -> u32 {
    ((u64::from(bytes) + (1 << 19)) >> 20) as u32
}

fn describe(value: Option<u32>) -> String {
    match value {
        Some(bytes) if bytes % (1 << 20) == 0 => {
            format!("{} MiB (0x{bytes:08X})", bytes >> 20)
        }
        Some(bytes) => {
            let mib = f64::from(bytes) / f64::from(1u32 << 20);
            let text = format!("{mib:.2}");
            let text = text.trim_end_matches('0').trim_end_matches('.');
            format!("{text} MiB (0x{bytes:08X})")
        }
        None => "not set (the driver's 512 MiB)".to_owned(),
    }
}

pub fn status(extra: &[String]) -> Result<()> {
    let names = status_names(own_path()?, extra)?;
    let drs = Drs::open()?;
    for exe in names {
        let (app, basename_can_set) = effective_application(&exe, |key| drs.application(key))?;
        let label = if basename_can_set {
            exe.rsplit('\\').next().unwrap_or(&exe)
        } else {
            &exe
        };
        if let Some(app) = app {
            let name = drs.profile_name(app.profile)?;
            println!(
                "{label}: profile \"{name}\", matched application \"{}\" (lookup \"{exe}\"), shader heap {}",
                app.name,
                describe(drs.heap(app.profile)?)
            );
        } else {
            println!(
                "{label}: in no profile, shader heap not set (the driver's 512 MiB); lookup \"{exe}\""
            );
        }
        if !basename_can_set {
            eprintln!(
                "{label}: the basename lookup resolves to a different profile; check the full path in NVIDIA Profile Inspector."
            );
        }
    }
    Ok(())
}

/// Effective heap size and whether the basename used by --mb targets its profile.
/// An unset value means the driver default; a failed query is unknown.
pub fn startup_heap(exe: Result<String>) -> Option<(Option<u32>, bool)> {
    let drs = Drs::open().ok()?;
    let read = exe.and_then(|exe| {
        let (app, basename_can_set) = effective_application(&exe, |key| drs.application(key))?;
        let heap = drs.application_heap(app.as_ref())?;
        if !basename_can_set {
            tracing::warn!(%exe, "NVIDIA shader heap: the basename write may target a different profile");
        }
        Ok((heap.map(heap_mib), basename_can_set))
    });
    match read {
        Ok(result) => Some(result),
        Err(error) => {
            tracing::warn!(%error, "NVIDIA effective shader heap could not be read");
            None
        }
    }
}

/// Heap size reported to the launcher for the runtime it started, including the default.
pub fn canonical_heap_mib() -> Result<u32> {
    let exe = own_path()?;
    let drs = Drs::open()?;
    let app = drs.application(&exe)?;
    Ok(drs.application_heap(app.as_ref())?.map_or(512, heap_mib))
}

pub fn install(mb: u32, exes: &[String]) -> Result<()> {
    if !SIZES_MB.contains(&mb) {
        bail!("--mb {mb}: use 1024 or 2048");
    }
    let bytes = bytes_of(mb);
    let drs = Drs::open()?;
    let ours = match drs.find_profile(PROFILE)? {
        Some(handle) => handle,
        None => drs.create_profile(PROFILE)?,
    };
    drs.set_heap(ours, bytes)?;
    for exe in exes {
        match drs.profile_of(exe)? {
            Some((_, name)) if name == PROFILE => println!("{exe}: already in \"{PROFILE}\""),
            Some((handle, name)) => {
                drs.set_heap(handle, bytes)?;
                println!(
                    "{exe}: is in the profile \"{name}\"; the shader heap is set there (remove will not undo that one)"
                );
            }
            None => {
                drs.add_app(ours, exe)?;
                println!("{exe}: added to \"{PROFILE}\"");
            }
        }
    }
    drs.save()?;
    println!(
        "shader heap set to {mb} MiB. Start the game again for it to apply; `vodka nv-profile --remove` takes it away."
    );
    Ok(())
}

pub fn remove() -> Result<()> {
    let drs = Drs::open()?;
    match drs.find_profile(PROFILE)? {
        Some(handle) => {
            drs.delete_profile(handle)?;
            drs.save()?;
            println!("removed the profile \"{PROFILE}\"; the driver's own settings apply again");
        }
        None => println!("there is no profile \"{PROFILE}\": nothing to remove"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_fractional_heap_sizes_and_round_the_integer_result() {
        assert_eq!(describe(None), "not set (the driver's 512 MiB)");
        assert_eq!(describe(Some(1024 << 20)), "1024 MiB (0x40000000)");
        assert_eq!(describe(Some(2048 << 20)), "2048 MiB (0x80000000)");
        assert_eq!(describe(Some(0x001C_0000)), "1.75 MiB (0x001C0000)");
        assert_eq!(describe(Some(0x001C_0001)), "1.75 MiB (0x001C0001)");

        assert_eq!(heap_mib(0x0017_FFFF), 1);
        assert_eq!(heap_mib(0x0018_0000), 2);
        assert_eq!(heap_mib(0x001C_0000), 2);
        assert_eq!(heap_mib(2048 << 20), 2048);
        assert_eq!(heap_mib(u32::MAX), 4096);
    }

    #[test]
    fn use_dos_or_unc_driver_keys_without_a_verbatim_prefix() {
        for (input, expected) in [
            (r"\\?\C:\Games ü\vodka.exe", r"C:\Games ü\vodka.exe"),
            ("C:/Games ü/vodka.exe", r"C:\Games ü\vodka.exe"),
            (
                r"\\?\UNC\server\share\vodka.exe",
                r"\\server\share\vodka.exe",
            ),
            ("//server/share/vodka.exe", r"\\server\share\vodka.exe"),
            ("runner", "runner.exe"),
        ] {
            assert_eq!(lookup_name(input).unwrap(), expected);
        }
        for invalid in [
            r"C:vodka.exe",
            r"\Games\vodka.exe",
            r"\\.\pipe\vodka.exe",
            r"\\?\GLOBALROOT\Device\vodka.exe",
            r"\\?\C:\Games.\vodka.exe",
            "larp\0.exe",
        ] {
            assert!(lookup_name(invalid).is_err(), "{invalid:?}");
        }
        let fits = format!("C:\\{}🦀.exe", "a".repeat(2038));
        assert_eq!(lookup_name(&fits).unwrap(), fits);
        assert!(lookup_name(&format!("{fits}x")).is_err());
    }

    #[test]
    fn inspect_two_install_paths_while_writes_register_one_basename() {
        let own = r"C:\Games\vodka.exe";
        let other = r"D:\Games\vodka.exe";
        let extra = [
            other.to_owned(),
            "vodka".to_owned(),
            own.to_ascii_lowercase(),
        ];
        assert_eq!(
            status_names(own.to_owned(), &extra).unwrap(),
            [own, other, "vodka.exe"]
        );
        assert_eq!(exe_names(Some(own), &extra), ["vodka.exe"]);
    }

    #[test]
    fn keep_the_effective_path_match_when_the_basename_resolves_elsewhere() {
        let path = r"C:\Games\vodka.exe";
        let app = |id, key: &str| MatchedApp {
            profile: std::ptr::without_provenance_mut(id),
            name: key.to_owned(),
        };
        for (path_id, basename_id, can_set) in [
            (1, 2, false),
            (2, 1, false),
            (1, 1, true),
            (0, 1, false),
            (1, 0, false),
            (0, 0, true),
        ] {
            let (found, basename_can_set) = effective_application(path, |key| {
                let id = if key == path {
                    path_id
                } else {
                    assert_eq!(key, "vodka.exe");
                    basename_id
                };
                Ok((id != 0).then(|| app(id, key)))
            })
            .unwrap();
            assert_eq!(
                found.as_ref().map(|app| app.name.as_str()),
                (path_id != 0).then_some(path)
            );
            assert_eq!(basename_can_set, can_set);
        }
        let (found, basename_can_set) = effective_application(path, |key| {
            if key == path {
                Ok(Some(app(1, key)))
            } else {
                bail!("ambiguous basename");
            }
        })
        .unwrap();
        assert_eq!(found.unwrap().name, path);
        assert!(!basename_can_set);
        assert!(effective_application(path, |_| bail!("effective lookup failed")).is_err());
    }
}
