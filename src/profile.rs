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
}
