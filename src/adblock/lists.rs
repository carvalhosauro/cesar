//! Filter list sources, refresh policy and rule merging.

use std::path::Path;
use std::time::{Duration, SystemTime};

use super::convert::{Rule, convert};

/// Lists are re-downloaded when older than this.
pub const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// WebKit refuses content-blocker lists larger than this.
pub const MAX_RULES: usize = 150_000;
/// (file name in the cache, URL).
pub const SOURCES: [(&str, &str); 2] = [
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
    ("easyprivacy.txt", "https://easylist.to/easylist/easyprivacy.txt"),
];

/// True when the cached list is missing or older than `MAX_AGE`.
pub fn needs_refresh(path: &Path, now: SystemTime) -> bool {
    let Ok(modified) = std::fs::metadata(path).and_then(|m| m.modified()) else {
        return true;
    };
    now.duration_since(modified).map_or(false, |age| age > MAX_AGE)
}

/// Converts several lists into one rule set (all exceptions after all other rules).
pub fn rules_from_lists(texts: &[&str]) -> Vec<Rule> {
    convert(&texts.join("\n"))
}

/// Keeps at most `cap` rules: every exception is kept (they sit at the end); the
/// blocking/hiding rules that do not fit are dropped from the end of their section.
pub fn cap_rules(rules: Vec<Rule>, cap: usize) -> Vec<Rule> {
    if rules.len() <= cap {
        return rules;
    }
    let (mut others, exceptions): (Vec<Rule>, Vec<Rule>) = rules
        .into_iter()
        .partition(|r| r.action.kind != "ignore-previous-rules");
    others.truncate(cap.saturating_sub(exceptions.len()));
    others.extend(exceptions);
    others.truncate(cap);
    others
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adblock::convert::convert;
    use std::time::{Duration, SystemTime};

    #[test]
    fn missing_or_old_list_needs_refresh() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("easylist.txt");
        assert!(needs_refresh(&path, SystemTime::now()));
        std::fs::write(&path, "x").unwrap();
        assert!(!needs_refresh(&path, SystemTime::now()));
        assert!(needs_refresh(
            &path,
            SystemTime::now() + MAX_AGE + Duration::from_secs(1)
        ));
    }

    #[test]
    fn cap_keeps_exceptions_and_drops_extra_blocks() {
        let rules = convert("||a.com^\n||b.com^\n||c.com^\n@@||ok.com^");
        let capped = cap_rules(rules, 3);
        assert_eq!(capped.len(), 3);
        assert_eq!(capped[2].action.kind, "ignore-previous-rules");
        assert_eq!(capped[0].action.kind, "block");
    }

    #[test]
    fn rules_from_several_lists_put_all_exceptions_last() {
        let rules = rules_from_lists(&["||a.com^\n@@||x.com^", "||b.com^"]);
        let kinds: Vec<&str> = rules.iter().map(|r| r.action.kind.as_str()).collect();
        assert_eq!(kinds, vec!["block", "block", "ignore-previous-rules"]);
    }
}
