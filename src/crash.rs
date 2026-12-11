//! A crash leaves a note in `pedalmate.log`. The Windows build has no
//! console, so without this a crash would close the window and say nothing
//! anywhere; on Linux and macOS the note still goes to the terminal too.

use crate::store::Paths;
use std::backtrace::Backtrace;
use std::panic::PanicHookInfo;

/// Write every panic, on any thread, to the log file, then do what Rust
/// does anyway (print it to the terminal).
pub fn install() {
    let log = Paths::new().log_file();
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let note = report(
            &chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            std::thread::current().name().unwrap_or("unnamed"),
            &message(info),
            &info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown place".into()),
            &from_the_panic(&Backtrace::force_capture().to_string()),
        );
        crate::store::append_log(&log, &note);
        default(info);
    }));
}

/// Write an error that stopped the app from starting (no window could be
/// opened), which on Windows would otherwise go nowhere.
pub fn log_startup_error(e: &dyn std::fmt::Display) {
    crate::store::append_log(
        &Paths::new().log_file(),
        &format!(
            "{}  {} {} could not start: {e}",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            crate::brand::NAME,
            env!("CARGO_PKG_VERSION")
        ),
    );
}

/// What the panic said: a `&str` or a `String` (from `panic!` with
/// arguments), or something else nobody can print.
fn message(info: &PanicHookInfo) -> String {
    let p = info.payload();
    p.downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "(no message)".into())
}

/// The backtrace from where the panic began, without the frames of this
/// hook and Rust's panic machinery above it.
fn from_the_panic(backtrace: &str) -> String {
    let lines: Vec<&str> = backtrace.lines().collect();
    match lines.iter().position(|l| l.contains("rust_begin_unwind")) {
        Some(i) => lines[i + 1..].join("\n"),
        None => backtrace.to_string(),
    }
}

/// The note for the log, the first line in the log's own form (time, two
/// spaces, text) so it sits among the other lines.
fn report(time: &str, thread: &str, message: &str, place: &str, backtrace: &str) -> String {
    format!(
        "{time}  CRASH in {} {} ({} {}), thread '{thread}' at {place}: {message}\n\
         Backtrace:\n{}",
        crate::brand::NAME,
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        backtrace.trim_end()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_names_the_version_thread_place_and_message() {
        let r = report(
            "2026-12-10 20:00:00",
            "terrain",
            "index out of bounds",
            "src/gfx/terrain.rs:10:5",
            "   0: pedalmate::main\n",
        );
        let first = r.lines().next().unwrap();
        assert!(first.starts_with("2026-12-10 20:00:00  CRASH in PedalMate "));
        assert!(first.contains(env!("CARGO_PKG_VERSION")));
        assert!(first.contains("thread 'terrain'"));
        assert!(first.ends_with("at src/gfx/terrain.rs:10:5: index out of bounds"));
        assert_eq!(r.lines().nth(1), Some("Backtrace:"));
        assert!(r.ends_with("pedalmate::main"));
    }

    #[test]
    fn the_backtrace_starts_where_the_panic_began() {
        let bt = "   0: pedalmate::crash::install::{closure#0}\n   \
                  1: __rustc::rust_begin_unwind\n   \
                  2: core::panicking::panic_fmt\n   \
                  3: pedalmate::main\n";
        assert_eq!(
            from_the_panic(bt),
            "   2: core::panicking::panic_fmt\n   3: pedalmate::main"
        );
        // A backtrace without that frame (not captured, say) is kept whole.
        assert_eq!(from_the_panic("disabled backtrace"), "disabled backtrace");
    }
}
