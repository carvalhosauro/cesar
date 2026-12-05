//! Where each profile keeps its data.

use std::path::{Path, PathBuf};

const MAX_ID_LEN: usize = 32;

#[derive(Debug, Clone)]
pub struct ProfilePaths {
    /// WebKit website data (cookies, local storage…).
    pub data: PathBuf,
    /// WebKit cache.
    pub cache: PathBuf,
    /// The Cesar SQLite database.
    pub db: PathBuf,
}

#[derive(Debug, PartialEq)]
pub enum ProfileError {
    InvalidId,
}

/// Profile ids are `[a-z0-9-]{1,32}` so they are always safe as a directory name.
pub fn profile_paths(data_home: &Path, cache_home: &Path, id: &str) -> Result<ProfilePaths, ProfileError> {
    let valid = !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !valid {
        return Err(ProfileError::InvalidId);
    }
    let root = data_home.join("cesar/profiles").join(id);
    Ok(ProfilePaths {
        data: root.join("webkit"),
        cache: cache_home.join("cesar/profiles").join(id),
        db: root.join("cesar.db"),
    })
}

/// Deletes a profile's data directory (database + website data) and its cache.
pub fn remove_profile_dirs(paths: &ProfilePaths) {
    if let Some(root) = paths.db.parent() {
        let _ = std::fs::remove_dir_all(root);
    }
    let _ = std::fs::remove_dir_all(&paths.cache);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_paths_layout_and_validation() {
        let p = profile_paths(Path::new("/d"), Path::new("/c"), "pessoal").unwrap();
        assert_eq!(p.db, PathBuf::from("/d/cesar/profiles/pessoal/cesar.db"));
        assert_eq!(p.data, PathBuf::from("/d/cesar/profiles/pessoal/webkit"));
        assert_eq!(p.cache, PathBuf::from("/c/cesar/profiles/pessoal"));
        assert_eq!(
            profile_paths(Path::new("/d"), Path::new("/c"), "../x").unwrap_err(),
            ProfileError::InvalidId
        );
    }

    #[test]
    fn remove_dirs_deletes_only_that_profile() {
        let (data, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let gone = profile_paths(data.path(), cache.path(), "trabalho").unwrap();
        let kept = profile_paths(data.path(), cache.path(), "pessoal").unwrap();
        for p in [&gone, &kept] {
            std::fs::create_dir_all(&p.data).unwrap();
            std::fs::create_dir_all(&p.cache).unwrap();
            std::fs::write(&p.db, "x").unwrap();
        }
        remove_profile_dirs(&gone);
        assert!(!gone.db.parent().unwrap().exists());
        assert!(!gone.cache.exists());
        assert!(kept.db.exists() && kept.data.exists() && kept.cache.exists());
        // Already gone: no panic.
        remove_profile_dirs(&gone);
    }
}
