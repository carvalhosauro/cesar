//! Socket and token locations; the token proves the caller can read a 0600 file.

use std::io::Read;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub struct AgentPaths {
    pub dir: PathBuf,
    pub socket: PathBuf,
    pub token: PathBuf,
}

/// `<runtime>/cesar/agent.sock` and `<runtime>/cesar/agent.token`.
pub fn agent_paths(runtime_dir: &Path) -> AgentPaths {
    let dir = runtime_dir.join("cesar");
    AgentPaths {
        socket: dir.join("agent.sock"),
        token: dir.join("agent.token"),
        dir,
    }
}

/// 32 random bytes as 64 hex digits.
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
        let p = agent_paths(dir.path());
        assert_eq!(p.socket, dir.path().join("cesar/agent.sock"));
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
    fn rejects_bad_token() {
        let t = new_token();
        assert!(token_matches(&t, &t));
        assert!(!token_matches(&t, ""));
        assert!(!token_matches(&t, &t[..63]));
        assert!(!token_matches(&t, &new_token()));
        assert!(!token_matches("", ""));
    }
}
