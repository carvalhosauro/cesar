//! A second, separate Cesar on the same desktop (`CESAR_INSTANCE=bench`): its own
//! application id, agent socket and data/cache folders, so benchmarks never touch the
//! browser in daily use.

/// Application id of the default instance.
pub const BASE_APP_ID: &str = "app.cesar.Cesar";

/// The instance name kept to what an application-id element allows.
pub fn sanitize(name: &str) -> Option<String> {
    let kept: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(MAX_NAME)
        .collect();
    match kept.chars().next() {
        None => None,
        Some(c) if c.is_ascii_digit() => Some(format!("i{}", &kept[..kept.len().min(MAX_NAME - 1)])),
        Some(_) => Some(kept),
    }
}

/// `CESAR_INSTANCE`, sanitized; `None` for the default instance.
pub fn name() -> Option<String> {
    std::env::var("CESAR_INSTANCE").ok().and_then(|n| sanitize(&n))
}

/// Longest instance name kept: app ids allow 255 characters and socket paths ~108 bytes.
const MAX_NAME: usize = 32;

/// Where an instance keeps data or cache: the XDG base itself for the default instance,
/// `<base>/cesar-instances/<name>` for a named one, so it never shares a profile (session
/// database, cookies) with the browser in daily use.
pub fn under(base: &std::path::Path, instance: Option<&str>) -> std::path::PathBuf {
    match instance {
        Some(name) => base.join("cesar-instances").join(name),
        None => base.to_path_buf(),
    }
}

pub fn app_id(instance: Option<&str>) -> String {
    match instance {
        Some(name) => format!("{BASE_APP_ID}.{name}"),
        None => BASE_APP_ID.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_keeps_app_id_characters() {
        assert_eq!(sanitize("bench").as_deref(), Some("bench"));
        assert_eq!(sanitize("a b/c-d_e").as_deref(), Some("abcd_e"));
        assert_eq!(sanitize("9x").as_deref(), Some("i9x"));
        assert_eq!(sanitize(""), None);
        assert_eq!(sanitize("../"), None);
    }

    #[test]
    fn named_instances_get_their_own_folders() {
        let base = std::path::Path::new("/home/u/.local/share");
        assert_eq!(under(base, None), base);
        assert_eq!(under(base, Some("bench")), base.join("cesar-instances/bench"));
    }

    #[test]
    fn long_names_are_cut() {
        assert_eq!(sanitize(&"a".repeat(300)).map(|n| n.len()), Some(MAX_NAME));
    }

    #[test]
    fn app_id_per_instance() {
        assert_eq!(app_id(None), "app.cesar.Cesar");
        assert_eq!(app_id(Some("bench")), "app.cesar.Cesar.bench");
    }
}
