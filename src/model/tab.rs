const MAX_TITLE_CHARS: usize = 80;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct TabId(pub u64);

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: TabId,
    pub url: String,
    pub title: String,
}

impl Tab {
    /// Title shown in the sidebar: the page title, else the URL's host, else the URL,
    /// cut to `MAX_TITLE_CHARS` with an ellipsis.
    pub fn display_title(&self) -> String {
        let title = self.title.trim();
        let text = if !title.is_empty() {
            title.to_string()
        } else {
            url::Url::parse(&self.url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_else(|| self.url.clone())
        };
        if text.chars().count() <= MAX_TITLE_CHARS {
            return text;
        }
        let mut cut: String = text.chars().take(MAX_TITLE_CHARS - 1).collect();
        cut.push('…');
        cut
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_title_falls_back_to_host() {
        let t = Tab {
            id: TabId(1),
            url: "https://github.com/x".into(),
            title: "   ".into(),
        };
        assert_eq!(t.display_title(), "github.com");
        let t = Tab {
            id: TabId(1),
            url: "about:blank".into(),
            title: String::new(),
        };
        assert_eq!(t.display_title(), "about:blank");
        let t = Tab {
            id: TabId(1),
            url: "u".into(),
            title: "a".repeat(200),
        };
        assert_eq!(t.display_title().chars().count(), 80);
        assert!(t.display_title().ends_with('…'));
    }
}
