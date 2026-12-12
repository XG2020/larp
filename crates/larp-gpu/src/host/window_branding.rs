//! Optional portable-launcher title and external icon for the shown window.
//! The icon stays outside the executable; none of the input handlers change.

use std::ffi::c_void;
use std::path::Path;
use std::sync::OnceLock;

#[link(name = "user32")]
unsafe extern "system" {
    fn LoadImageW(
        instance: *mut c_void,
        name: *const u16,
        kind: u32,
        x: i32,
        y: i32,
        flags: u32,
    ) -> *mut c_void;
    fn GetSystemMetrics(index: i32) -> i32;
    fn PostMessageW(window: *mut c_void, message: u32, wparam: usize, lparam: isize) -> i32;
    fn SetClassLongPtrW(window: *mut c_void, index: i32, value: isize) -> usize;
    fn SetWindowTextW(window: *mut c_void, text: *const u16) -> i32;
}

fn parse_title(value: &str) -> Option<String> {
    (!value.trim().is_empty() && !value.contains('\0')).then(|| value.to_owned())
}

pub(super) fn title() -> Option<String> {
    std::env::var("LARP_TITLE")
        .ok()
        .as_deref()
        .and_then(parse_title)
}

fn icons_from_path(path: &Path) -> [usize; 2] {
    use std::os::windows::ffi::OsStrExt;

    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SM_CXICON/SM_CYICON and SM_CXSMICON/SM_CYSMICON.
    [(11, 12), (49, 50)].map(|(x, y)| {
        // SAFETY: live NUL-terminated filename. IMAGE_ICON with LR_LOADFROMFILE
        // returns an independently owned HICON, retained by the caller.
        unsafe {
            LoadImageW(
                std::ptr::null_mut(),
                name.as_ptr(),
                1,
                GetSystemMetrics(x),
                GetSystemMetrics(y),
                0x10,
            ) as usize
        }
    })
}

pub(super) fn apply(window: *mut c_void, own_class: bool) {
    // Handles must remain valid for WM_SETICON and class icons until process exit.
    static ICONS: OnceLock<[usize; 2]> = OnceLock::new();
    let icons = ICONS.get_or_init(|| {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|bin| bin.join("window.ico")))
            .map_or([0; 2], |path| icons_from_path(&path))
    });
    for ((kind, class_index), icon) in [(1, -14), (0, -34)].into_iter().zip(icons.iter().copied()) {
        if icon != 0 {
            // SAFETY: the presenter's live HWND and retained HICON. Class icons
            // are changed only for our own class, never a title's shared class.
            unsafe {
                if own_class {
                    SetClassLongPtrW(window, class_index, icon as isize);
                }
                // WM_SETICON carries a handle, not a borrowed buffer. Posting
                // avoids waiting for a title thread from the render thread.
                PostMessageW(window, 0x0080, kind, icon as isize);
            }
        }
    }
    if let Some(title) = title() {
        let window = window as usize;
        // SetWindowText sends to the window thread. Do it away from rendering,
        // as with the existing performance caption setter.
        let _ = std::thread::Builder::new()
            .name("vodka-window-title".into())
            .spawn(move || {
                let text: Vec<u16> = title.encode_utf16().chain([0]).collect();
                // SAFETY: the HWND is queried by user32, and the text lives through
                // this synchronous call. The window may have closed in the meantime.
                unsafe {
                    SetWindowTextW(window as *mut c_void, text.as_ptr());
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::{icons_from_path, parse_title};

    #[test]
    fn custom_window_title_preserves_unicode_and_rejects_invalid_text() {
        assert_eq!(
            parse_title(" 我的启动器 — Custom "),
            Some(" 我的启动器 — Custom ".into())
        );
        assert_eq!(parse_title("  \t"), None);
        assert_eq!(parse_title("title\0hidden"), None);
    }

    #[test]
    fn external_icon_loads_both_window_sizes_and_missing_icon_is_optional() {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn DestroyIcon(icon: *mut std::ffi::c_void) -> i32;
        }

        // A generated 16x16, 32-bit ICO fixture. No bundled branding asset.
        let mut bytes = vec![0, 0, 1, 0, 1, 0, 16, 16, 0, 0, 1, 0, 32, 0];
        bytes.extend_from_slice(&(40u32 + 16 * 16 * 4 + 16 * 4).to_le_bytes());
        bytes.extend_from_slice(&22u32.to_le_bytes());
        bytes.extend_from_slice(&40u32.to_le_bytes());
        bytes.extend_from_slice(&16i32.to_le_bytes());
        bytes.extend_from_slice(&32i32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&32u16.to_le_bytes());
        bytes.extend_from_slice(&[0; 24]);
        for _ in 0..16 * 16 {
            bytes.extend_from_slice(&[0x20, 0x80, 0xe0, 0xff]);
        }
        bytes.extend_from_slice(&[0; 16 * 4]);
        let path =
            std::env::temp_dir().join(format!("vodka-window-icon-{}.ico", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let icons = icons_from_path(&path);
        std::fs::remove_file(&path).unwrap();
        assert!(
            icons.iter().all(|&icon| icon != 0),
            "both window sizes must load from an external ICO"
        );
        assert_eq!(icons_from_path(&path), [0; 2]);
        for icon in icons {
            // SAFETY: handles owned by this test, never installed on a window.
            assert_ne!(unsafe { DestroyIcon(icon as *mut _) }, 0);
        }
    }
}
