//! On Linux, how the window reaches the screen: as a Wayland window, or as an
//! X11 window through XWayland.
//!
//! On a laptop whose dedicated graphics card draws for a screen wired to the
//! other graphics chip (NVIDIA's render offload, which the desktop starts
//! VeloForge with: `PrefersNonDefaultGPU`), a Wayland window's frames reach
//! the screen a refresh late: on an MX250 under GNOME the app could not draw
//! faster than 30 frames a second however little it drew (on Low, 30.6 a
//! second as a Wayland window, 58.5 through XWayland), and on High a frame
//! waited 10 ms to be shown instead of 5. So there, unless Settings says
//! otherwise, the window is opened through XWayland.

// Chosen between only on Linux; elsewhere the window is the system's own.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::sync::OnceLock;

/// `Settings::window_system`: let the app choose, or always one way.
pub const AUTOMATIC: u8 = 0;
pub const WAYLAND: u8 = 1;
pub const X11: u8 = 2;

/// How the window was opened this time, and why: for the log and Settings.
pub static CHOSEN: OnceLock<String> = OnceLock::new();

/// What the session offers.
#[derive(Clone, Copy, Debug)]
pub struct Session {
    /// A Wayland desktop.
    pub wayland: bool,
    /// XWayland is running in it, and the X11 libraries the window needs are
    /// installed.
    pub x11: bool,
    /// The NVIDIA card draws for a screen on the other graphics chip.
    pub nvidia_offload: bool,
}

/// Whether to open the window through XWayland, given the choice in
/// Settings, and how it is opened, in words.
pub fn decide(choice: u8, s: Session) -> (bool, &'static str) {
    if !s.wayland {
        return (false, "X11");
    }
    if !s.x11 {
        return (false, "Wayland (XWayland or its libraries are not there)");
    }
    match choice {
        X11 => (true, "X11 through XWayland (chosen in Settings)"),
        WAYLAND => (false, "Wayland (chosen in Settings)"),
        _ if s.nvidia_offload => (
            true,
            "X11 through XWayland (the NVIDIA card draws for the screen: its frames are shown \
             sooner this way)",
        ),
        _ => (false, "Wayland"),
    }
}

/// The session the app is starting in.
#[cfg(target_os = "linux")]
pub fn session() -> Session {
    let set = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    Session {
        wayland: set("WAYLAND_DISPLAY"),
        x11: set("DISPLAY") && x11_libraries(),
        nvidia_offload: std::env::var("__NV_PRIME_RENDER_OFFLOAD").is_ok_and(|v| v == "1"),
    }
}

/// Whether the libraries an X11 window loads are installed (the window
/// library stops the app if one is missing, rather than falling back).
#[cfg(target_os = "linux")]
fn x11_libraries() -> bool {
    use std::ffi::{c_char, c_int, c_void, CString};
    extern "C" {
        fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
    }
    const RTLD_LAZY: c_int = 1;
    [
        "libX11.so.6",
        "libX11-xcb.so.1",
        "libXcursor.so.1",
        "libXrandr.so.2",
        "libXi.so.6",
        "libxkbcommon-x11.so.0",
    ]
    .iter()
    .all(|name| {
        let name = CString::new(*name).expect("no NUL in a library name");
        // SAFETY: dlopen with a valid C string; a library it opens is closed
        // again at once (they are opened for good when the window is made).
        unsafe {
            let handle = dlopen(name.as_ptr(), RTLD_LAZY);
            if handle.is_null() {
                false
            } else {
                dlclose(handle);
                true
            }
        }
    })
}

/// The window choice saved in Settings (read before the window opens, so
/// before the rest of the settings are).
#[cfg(target_os = "linux")]
pub fn saved_choice() -> u8 {
    let path = crate::store::Paths::new().state_file();
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|v| v["settings"]["window_system"].as_u64())
        .map_or(AUTOMATIC, |c| c.min(X11 as u64) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: Session = Session {
        wayland: true,
        x11: true,
        nvidia_offload: true,
    };

    #[test]
    fn an_nvidia_laptop_on_wayland_opens_through_xwayland() {
        assert!(decide(AUTOMATIC, LAPTOP).0);
    }

    #[test]
    fn otherwise_wayland_stays_wayland() {
        let one_chip = Session {
            nvidia_offload: false,
            ..LAPTOP
        };
        assert!(!decide(AUTOMATIC, one_chip).0);
        assert!(decide(X11, one_chip).0, "unless Settings asks for X11");
    }

    #[test]
    fn settings_can_keep_wayland() {
        assert!(!decide(WAYLAND, LAPTOP).0);
    }

    #[test]
    fn never_x11_where_it_cannot_open() {
        for s in [
            Session {
                x11: false,
                ..LAPTOP
            },
            Session {
                wayland: false,
                ..LAPTOP
            },
        ] {
            for choice in [AUTOMATIC, WAYLAND, X11] {
                assert!(!decide(choice, s).0, "{s:?}, choice {choice}");
            }
        }
    }
}
