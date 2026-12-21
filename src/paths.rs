//! Where local state lives.
//!
//! **Data isolation:** mock/demo data must never share a database with real data. The database
//! file name is derived from `--source`, and `--db <PATH>` overrides it explicitly.

use std::path::{Path, PathBuf};

use directories::ProjectDirs;

use crate::model::Source;

#[derive(Debug, thiserror::Error)]
pub enum PathError {
    #[error("could not determine a data directory; pass --db <PATH>")]
    NoDataDir,
}

/// Platform data directory for this app (`~/.local/share/wealthytui` on Linux).
pub fn data_dir() -> Option<PathBuf> {
    ProjectDirs::from("", "", "wealthytui").map(|dirs| dirs.data_local_dir().to_path_buf())
}

/// Move the old `stash-tui` config/data directories to the `wealthytui` names once, before any
/// logging or database work starts. Existing installs keep their token, history, logs and caches.
pub fn migrate_legacy() {
    let Some(new) = ProjectDirs::from("", "", "wealthytui") else {
        return;
    };
    let Some(old) = ProjectDirs::from("", "", "stash-tui") else {
        return;
    };
    move_if_new_is_missing(old.config_dir(), new.config_dir());
    move_if_new_is_missing(old.data_local_dir(), new.data_local_dir());
}

fn move_if_new_is_missing(old: &Path, new: &Path) {
    if old == new || !old.exists() || new.exists() {
        return;
    }
    if let Some(parent) = new.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return;
    }
    // A failed rename leaves the old directory untouched; the app then starts fresh and the user
    // can still point `--db` at the old file.
    let _ = std::fs::rename(old, new);
}

/// Database file for a source. One file per source, unless the user passes `--db`.
pub fn database_path(source: Source, override_path: Option<&Path>) -> Result<PathBuf, PathError> {
    if let Some(path) = override_path {
        return Ok(path.to_path_buf());
    }
    let dir = data_dir().ok_or(PathError::NoDataDir)?;
    Ok(dir.join(format!("{}.sqlite3", source.as_str())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_source_gets_its_own_database_file() {
        let dir = data_dir();
        if dir.is_none() {
            return; // platform without a data dir; --db is required and tested below
        }
        let mock = database_path(Source::Mock, None).unwrap();
        let poe1 = database_path(Source::Poe1, None).unwrap();
        let live = database_path(Source::Live, None).unwrap();
        let ggg = database_path(Source::Ggg, None).unwrap();
        let public = database_path(Source::Public, None).unwrap();
        assert_ne!(mock, live);
        assert_ne!(mock, poe1);
        assert_ne!(poe1, live);
        assert_ne!(ggg, live);
        assert_ne!(public, ggg);
        assert_eq!(mock.file_name().unwrap(), "mock.sqlite3");
        assert_eq!(poe1.file_name().unwrap(), "poe1.sqlite3");
        assert_eq!(live.file_name().unwrap(), "live.sqlite3");
        assert_eq!(ggg.file_name().unwrap(), "ggg.sqlite3");
        assert_eq!(public.file_name().unwrap(), "public.sqlite3");
    }

    #[test]
    fn override_wins_for_every_source() {
        let path = Path::new("/tmp/custom-stash.sqlite3");
        for source in [
            Source::Mock,
            Source::Poe1,
            Source::Live,
            Source::Ggg,
            Source::Public,
        ] {
            assert_eq!(database_path(source, Some(path)).unwrap(), path);
        }
    }

    #[test]
    fn legacy_directories_move_when_the_new_name_does_not_exist_yet() {
        let dir = tempfile::TempDir::new().unwrap();
        let old = dir.path().join("stash-tui");
        let new = dir.path().join("wealthytui");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("ggg.sqlite3"), b"old data").unwrap();

        move_if_new_is_missing(&old, &new);
        assert!(
            new.join("ggg.sqlite3").exists(),
            "data moved to the new name"
        );
        assert!(!old.exists(), "the old directory is gone after the move");

        // A second run must never overwrite a directory that already exists.
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("do-not-touch"), b"old").unwrap();
        move_if_new_is_missing(&old, &new);
        assert!(old.join("do-not-touch").exists());
        assert!(!new.join("do-not-touch").exists());
    }
}
