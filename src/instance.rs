//! A second, separate Cesar on the same desktop (`CESAR_INSTANCE=bench`): its own
//! application id and agent socket, so benchmarks never touch the browser in daily use.

/// Application id of the default instance.
pub const BASE_APP_ID: &str = "app.cesar.Cesar";

/// The instance name kept to what an application-id element allows.
pub fn sanitize(name: &str) -> Option<String> {
    let kept: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    match kept.chars().next() {
        None => None,
        Some(c) if c.is_ascii_digit() => Some(format!("i{kept}")),
        Some(_) => Some(kept),
    }
}

/// `CESAR_INSTANCE`, sanitized; `None` for the default instance.
pub fn name() -> Option<String> {
    std::env::var("CESAR_INSTANCE").ok().and_then(|n| sanitize(&n))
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
    fn app_id_per_instance() {
        assert_eq!(app_id(None), "app.cesar.Cesar");
        assert_eq!(app_id(Some("bench")), "app.cesar.Cesar.bench");
    }
}
