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

/// Platform data directory for this app (`~/.local/share/stash-tui` on Linux).
pub fn data_dir() -> Option<PathBuf> {
    ProjectDirs::from("", "", "stash-tui").map(|dirs| dirs.data_local_dir().to_path_buf())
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
        assert_ne!(mock, live);
        assert_ne!(mock, poe1);
        assert_ne!(poe1, live);
        assert_ne!(ggg, live);
        assert_eq!(mock.file_name().unwrap(), "mock.sqlite3");
        assert_eq!(poe1.file_name().unwrap(), "poe1.sqlite3");
        assert_eq!(live.file_name().unwrap(), "live.sqlite3");
        assert_eq!(ggg.file_name().unwrap(), "ggg.sqlite3");
    }

    #[test]
    fn override_wins_for_every_source() {
        let path = Path::new("/tmp/custom-stash.sqlite3");
        for source in [Source::Mock, Source::Poe1, Source::Live, Source::Ggg] {
            assert_eq!(database_path(source, Some(path)).unwrap(), path);
        }
    }
}
