//! Socket and token locations; the token proves the caller can read a 0600 file.

use std::io::Read;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub struct AgentPaths {
    pub dir: PathBuf,
    pub socket: PathBuf,
    pub token: PathBuf,
}

/// `<runtime>/cesar/agent.sock` and `<runtime>/cesar/agent.token`; a named instance uses
/// `<runtime>/cesar-<name>/`.
pub fn agent_paths(runtime_dir: &Path, instance: Option<&str>) -> AgentPaths {
    let dir = runtime_dir.join(instance.map_or_else(|| "cesar".to_string(), |n| format!("cesar-{n}")));
    AgentPaths {
        socket: dir.join("agent.sock"),
        token: dir.join("agent.token"),
        dir,
    }
}

/// `$XDG_RUNTIME_DIR`, else the same fallback GLib uses on the app side
/// (`$XDG_CACHE_HOME`, else `~/.cache`) — never a shared folder like /tmp.
pub fn runtime_dir_from(runtime: Option<PathBuf>, cache: Option<PathBuf>, home: Option<PathBuf>) -> PathBuf {
    runtime
        .filter(|p| p.is_absolute())
        .or_else(|| cache.filter(|p| p.is_absolute()))
        .unwrap_or_else(|| home.unwrap_or_else(|| PathBuf::from("/")).join(".cache"))
}

pub fn runtime_dir() -> PathBuf {
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
    runtime_dir_from(var("XDG_RUNTIME_DIR"), var("XDG_CACHE_HOME"), var("HOME"))
}

/// The folder and token must belong to this user and be private (0700 / 0600):
/// otherwise another local user could have planted them.
pub fn check_private(p: &AgentPaths) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let me = std::fs::metadata("/proc/self").map_err(|e| e.to_string())?.uid();
    for (path, mode) in [(&p.dir, 0o700), (&p.token, 0o600)] {
        let m = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if m.uid() != me || m.mode() & 0o777 != mode {
            return Err(format!("{} não é privado deste usuário", path.display()));
        }
    }
    Ok(())
}

/// 32 random bytes as 64 hex digits.
#[expect(
    clippy::expect_used,
    reason = "without randomness the bridge cannot be secured; aborting is the only safe outcome"
)]
pub fn new_token() -> String {
    let mut bytes = [0u8; 32];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .expect("/dev/urandom readable");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Folder 0700, file 0600, written to a temp file and renamed into place.
pub fn write_token(p: &AgentPaths, token: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(&p.dir)?;
    std::fs::set_permissions(&p.dir, std::fs::Permissions::from_mode(0o700))?;
    let tmp = p.token.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(token.as_bytes())?;
    }
    std::fs::rename(&tmp, &p.token)
}

pub fn read_token(p: &AgentPaths) -> std::io::Result<String> {
    Ok(std::fs::read_to_string(&p.token)?.trim().to_string())
}

/// Constant-time comparison; an empty expected token never matches.
pub fn token_matches(expected: &str, got: &str) -> bool {
    if expected.is_empty() || expected.len() != got.len() {
        return false;
    }
    expected.bytes().zip(got.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn token_file_is_private() {
        let dir = tempfile::tempdir().unwrap();
        let p = agent_paths(dir.path(), None);
        assert_eq!(p.socket, dir.path().join("cesar/agent.sock"));
        let bench = agent_paths(dir.path(), Some("bench"));
        assert_eq!(bench.socket, dir.path().join("cesar-bench/agent.sock"));
        assert_eq!(bench.token, dir.path().join("cesar-bench/agent.token"));
        let t = new_token();
        assert_eq!(t.len(), 64);
        assert!(t.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(t, new_token());
        write_token(&p, &t).unwrap();
        let mode = |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&p.dir), 0o700);
        assert_eq!(mode(&p.token), 0o600);
        assert_eq!(read_token(&p).unwrap(), t);
    }

    #[test]
    fn private_check_refuses_shared_folders() {
        let dir = tempfile::tempdir().unwrap();
        let p = agent_paths(dir.path(), None);
        assert!(check_private(&p).is_err(), "missing files");
        write_token(&p, &new_token()).unwrap();
        assert!(check_private(&p).is_ok());
        std::fs::set_permissions(&p.token, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(check_private(&p).is_err(), "token readable by others");
        std::fs::set_permissions(&p.token, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::set_permissions(&p.dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(check_private(&p).is_err(), "folder open to others");
    }

    #[test]
    fn runtime_dir_falls_back_like_glib() {
        assert_eq!(
            runtime_dir_from(Some("/run/user/1000".into()), Some("/c".into()), Some("/h".into())),
            std::path::PathBuf::from("/run/user/1000")
        );
        assert_eq!(
            runtime_dir_from(None, Some("/c".into()), Some("/h".into())),
            std::path::PathBuf::from("/c")
        );
        assert_eq!(
            runtime_dir_from(None, None, Some("/h".into())),
            std::path::PathBuf::from("/h/.cache")
        );
    }

    #[test]
    fn rejects_bad_token() {
        let t = new_token();
        assert!(token_matches(&t, &t));
        assert!(!token_matches(&t, ""));
        assert!(!token_matches(&t, &t[..63]));
        assert!(!token_matches(&t, &new_token()));
        assert!(!token_matches("", ""));
    }
}
