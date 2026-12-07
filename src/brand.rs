//! The app's name and ids, in one place. A rider or the operating system
//! sees these: the window title, the app id the desktop matches to its menu
//! entry, the data folder, and where the update check looks.

/// The name riders see.
pub const NAME: &str = "PedalMate";
/// The machine id: crate and program name, data folder, desktop entry and
/// icon name.
pub const ID: &str = "pedalmate";
/// Environment variable that points the app at another data folder.
pub const DATA_ENV: &str = "PEDALMATE_DATA";
/// The newest release, as GitHub describes it.
pub const LATEST_URL: &str = "https://api.github.com/repos/cdwilson127/pedalmate/releases/latest";
/// Where people can see every release.
pub const RELEASES_PAGE: &str = "https://github.com/cdwilson127/pedalmate/releases";
/// The project's page.
pub const REPO_URL: &str = "https://github.com/cdwilson127/pedalmate";

/// The app this one is based on.
pub const UPSTREAM_NAME: &str = "VeloForge";
/// Its data folder name and environment variable.
pub const UPSTREAM_ID: &str = "veloforge";
pub const UPSTREAM_DATA_ENV: &str = "VELOFORGE_DATA";
/// The release this one was last merged from.
pub const UPSTREAM_VERSION: &str = "1.16.0";
