//! First start: if PedalMate's data folder is empty and VeloForge has one,
//! offer once to copy the rider's settings and rides across. It copies and
//! never moves, so VeloForge keeps working as it was. Saying no is
//! remembered with a small marker file in PedalMate's folder.

use crate::brand;
use crate::store::Paths;
use std::path::{Path, PathBuf};

/// Left in PedalMate's folder when the rider says no, so it is not asked
/// again.
const DECLINED: &str = "import-declined";

/// VeloForge's data folder: where its own override points, else where it
/// keeps its data on this system.
fn upstream_dir() -> Option<PathBuf> {
    std::env::var_os(brand::UPSTREAM_DATA_ENV)
        .map(PathBuf::from)
        .or_else(|| {
            directories::ProjectDirs::from("", "", brand::UPSTREAM_ID)
                .map(|p| p.data_dir().to_path_buf())
        })
}

fn is_empty(dir: &Path) -> bool {
    !std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_some())
}

/// Is there something to offer: our folder holds nothing and theirs holds
/// settings or rides.
fn worth_offering(own: &Path, upstream: &Path) -> bool {
    is_empty(own) && (upstream.join("state.json").is_file() || upstream.join("activities").is_dir())
}

/// Copy `from` into `to`, leaving anything already there alone. Logs are
/// not rides or settings, so they stay behind. Gives the number of files
/// copied.
fn copy_across(from: &Path, to: &Path) -> std::io::Result<usize> {
    std::fs::create_dir_all(to)?;
    let mut copied = 0;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        let target = to.join(&name);
        if entry.file_type()?.is_dir() {
            copied += copy_across(&entry.path(), &target)?;
        } else if name.to_string_lossy().ends_with(".log") || target.exists() {
            continue;
        } else {
            std::fs::copy(entry.path(), &target)?;
            copied += 1;
        }
    }
    Ok(copied)
}

fn remember_declined(own: &Path) {
    let _ = std::fs::create_dir_all(own);
    let _ = std::fs::write(own.join(DECLINED), "");
}

fn ask() -> Option<bool> {
    let answer = rfd::MessageDialog::new()
        .set_title(format!("Welcome to {}", brand::NAME))
        .set_description(format!(
            "{} found your {} settings and rides.\n\n\
             Copy them across? Your {} files are left as they are.",
            brand::NAME,
            brand::UPSTREAM_NAME,
            brand::UPSTREAM_NAME
        ))
        .set_buttons(rfd::MessageButtons::YesNo)
        .show();
    match answer {
        rfd::MessageDialogResult::Yes => Some(true),
        rfd::MessageDialogResult::No => Some(false),
        _ => None,
    }
}

/// Run before the app starts. Does nothing unless there is something to
/// offer.
pub fn offer_import() {
    let own = Paths::new().data;
    let Some(upstream) = upstream_dir() else {
        return;
    };
    if upstream == own || !worth_offering(&own, &upstream) {
        return;
    }
    match ask() {
        Some(true) => match copy_across(&upstream, &own) {
            Ok(n) => eprintln!(
                "{}: copied {n} files from {}",
                brand::ID,
                upstream.display()
            ),
            Err(e) => {
                eprintln!(
                    "{}: could not copy from {}: {e}",
                    brand::ID,
                    upstream.display()
                );
                rfd::MessageDialog::new()
                    .set_title(brand::NAME)
                    .set_description(format!(
                        "Copying from {} did not finish: {e}.\n\nYour {} files are untouched.",
                        brand::UPSTREAM_NAME,
                        brand::UPSTREAM_NAME
                    ))
                    .set_buttons(rfd::MessageButtons::Ok)
                    .show();
            }
        },
        Some(false) => remember_declined(&own),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("pedalmate-migrate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn offered_only_to_an_empty_folder_beside_a_used_one() {
        let (own, up) = (temp("own"), temp("up"));
        // Nothing to copy from.
        assert!(!worth_offering(&own, &up));
        std::fs::create_dir_all(&up).unwrap();
        std::fs::write(up.join("state.json"), "{}").unwrap();
        assert!(worth_offering(&own, &up));
        // Declining leaves a marker, so the folder is no longer empty.
        remember_declined(&own);
        assert!(!worth_offering(&own, &up));
        let _ = std::fs::remove_dir_all(&own);
        let _ = std::fs::remove_dir_all(&up);
    }

    #[test]
    fn copies_rides_and_settings_and_leaves_the_original() {
        let (own, up) = (temp("own2"), temp("up2"));
        std::fs::create_dir_all(up.join("activities")).unwrap();
        std::fs::write(up.join("state.json"), "{\"a\":1}").unwrap();
        std::fs::write(up.join("activities").join("ride.fit"), "fit").unwrap();
        std::fs::write(up.join("veloforge.log"), "log").unwrap();
        assert_eq!(copy_across(&up, &own).unwrap(), 2);
        assert_eq!(
            std::fs::read_to_string(own.join("state.json")).unwrap(),
            "{\"a\":1}"
        );
        assert!(own.join("activities").join("ride.fit").is_file());
        assert!(!own.join("veloforge.log").exists());
        assert!(
            up.join("state.json").is_file() && up.join("activities").join("ride.fit").is_file()
        );
        // A second copy does not overwrite what is there.
        std::fs::write(own.join("state.json"), "mine").unwrap();
        assert_eq!(copy_across(&up, &own).unwrap(), 0);
        assert_eq!(
            std::fs::read_to_string(own.join("state.json")).unwrap(),
            "mine"
        );
        let _ = std::fs::remove_dir_all(&own);
        let _ = std::fs::remove_dir_all(&up);
    }
}
