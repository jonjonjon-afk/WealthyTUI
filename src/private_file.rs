//! Private (`0600`) file helpers shared by the OAuth token store.
//!
//! These are the parts of the old cookie-credential module that the live code still needs. The
//! Wealthy Exile cookie flow itself is no longer shipped.
//!
//! On Unix, files are created with mode `0600` and the parent directory is fsynced after the
//! atomic rename, so a crash cannot lose a freshly rotated refresh token. On Windows there is no
//! `0600` equivalent: the file inherits the ACL of the user's profile directory, and the permission
//! check is a no-op.

use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum CredentialError {
    #[error("credential file {path} is accessible by other users; chmod 600 it")]
    InsecurePermissions { path: PathBuf },
    #[error("could not read credential file {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("could not save credential file {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
}

/// Read a `0600` file, returning `Ok(None)` only when it does not exist.
///
/// A file that other users can read is an error, never a warning: a token that can be read by
/// everyone must be replaced, not used.
pub fn read_private_file(path: &Path) -> Result<Option<String>, CredentialError> {
    match std::fs::metadata(path) {
        Ok(_) => {}
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(CredentialError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    }
    check_permissions(path)?;
    std::fs::read_to_string(path)
        .map(Some)
        .map_err(|source| CredentialError::Io {
            path: path.to_path_buf(),
            source,
        })
}

/// Atomically write a private (`0600`) file. The previous file survives any failure.
pub fn save_private_file(path: &Path, contents: &str) -> Result<(), CredentialError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    if let Some(parent) = parent {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(parent)
            .map_err(|source| CredentialError::Write {
                path: parent.to_path_buf(),
                source,
            })?;
    }

    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "private".to_owned());
    let directory = parent.unwrap_or_else(|| Path::new("."));
    let temp = match write_private_temp(directory, &file_name, contents) {
        Ok(temp) => temp,
        Err(source) => {
            return Err(CredentialError::Write {
                path: path.to_path_buf(),
                source,
            });
        }
    };

    if let Err(source) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(CredentialError::Write {
            path: path.to_path_buf(),
            source,
        });
    }
    if let Err(error) = sync_parent_directory(path) {
        // The token is already safely renamed into place; a directory fsync failure is worth a
        // warning but must not turn a successful save into an error.
        tracing::warn!(
            path = %path.display(),
            %error,
            "could not sync the credential directory"
        );
    }
    Ok(())
}

/// Flush the directory entry created by the rename. Unix only; Windows has no directory handle to
/// open and fsync, and the write itself was already flushed by [`write_private_temp`].
#[cfg(unix)]
fn sync_parent_directory(path: &Path) -> std::io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::File::open(parent)?.sync_all()
}

#[cfg(not(unix))]
fn sync_parent_directory(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

fn write_private_temp(
    directory: &Path,
    file_name: &str,
    contents: &str,
) -> std::io::Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    for _ in 0..32 {
        let temp = directory.join(format!(
            ".{file_name}.tmp-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = match options.open(&temp) {
            Ok(file) => file,
            Err(source) if source.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(source) => return Err(source),
        };
        let result = (|| -> std::io::Result<()> {
            file.write_all(contents.as_bytes())?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
            }
            Ok(())
        })();
        if let Err(source) = result {
            let _ = std::fs::remove_file(&temp);
            return Err(source);
        }
        return Ok(temp);
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not create a unique temporary file",
    ))
}

#[cfg(unix)]
fn check_permissions(path: &Path) -> Result<(), CredentialError> {
    use std::os::unix::fs::PermissionsExt;
    let metadata = std::fs::metadata(path).map_err(|source| CredentialError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    if metadata.permissions().mode() & 0o077 != 0 {
        return Err(CredentialError::InsecurePermissions {
            path: path.to_path_buf(),
        });
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_permissions(_path: &Path) -> Result<(), CredentialError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write_mode(path: &Path, text: &str, mode: u32) {
        std::fs::write(path, text).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        #[cfg(not(unix))]
        {
            let _ = mode;
        }
    }

    #[test]
    fn a_saved_file_is_private_and_replaces_the_old_contents() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("nested/ggg-oauth.json");
        save_private_file(&path, "{\"a\":1}").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"a\":1}\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        save_private_file(&path, "{\"a\":2}").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"a\":2}\n");
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_saved_file_has_a_syncable_parent_directory() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("syncable/ggg-oauth.json");
        save_private_file(&path, "{\"a\":1}").unwrap();
        assert!(sync_parent_directory(&path).is_ok());
    }

    #[test]
    fn missing_files_are_none_and_world_readable_files_are_refused() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("token.json");
        assert!(read_private_file(&path).unwrap().is_none());
        write_mode(&path, "secret", 0o644);
        #[cfg(unix)]
        assert!(matches!(
            read_private_file(&path),
            Err(CredentialError::InsecurePermissions { .. })
        ));
        write_mode(&path, "secret", 0o600);
        assert_eq!(read_private_file(&path).unwrap().as_deref(), Some("secret"));
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_save_keeps_the_previous_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("token.json");
        write_mode(&path, "old", 0o600);
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
        let result = save_private_file(&path, "new");
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(matches!(result, Err(CredentialError::Write { .. })));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
    }
}
