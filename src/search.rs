//! Ranks what the search box shows: open the typed address or search the web, then
//! matching open tabs, then matching history.

use crate::model::TabId;
use crate::store::HistoryEntry;
use crate::url_input::{SearchEngine, normalize_input};

pub const MAX_TABS: usize = 5;
pub const MAX_HISTORY: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub enum SearchRow {
    /// Go to this (normalized) address.
    Open(String),
    /// Search the web for the query.
    Web {
        query: String,
        url: String,
    },
    Tab(TabId),
    History {
        url: String,
        title: String,
    },
}

/// An open tab as the search sees it.
pub struct TabHit<'a> {
    pub id: TabId,
    pub title: &'a str,
    pub url: &'a str,
}

/// Lowercase without accents, for matching ("Música" → "musica").
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            other => other,
        })
        .collect()
}

/// `tabs` come in recent-use order; `history` newest first (already filtered by the store).
pub fn rank(query: &str, tabs: &[TabHit], history: &[HistoryEntry], engine: SearchEngine) -> Vec<SearchRow> {
    let q = query.trim();
    if q.is_empty() {
        return tabs.iter().take(MAX_TABS).map(|t| SearchRow::Tab(t.id)).collect();
    }
    let mut rows = Vec::new();
    let search_url = engine.search_url(q);
    match normalize_input(q, engine) {
        Some(url) if url != search_url => rows.push(SearchRow::Open(url)),
        _ => rows.push(SearchRow::Web {
            query: q.to_string(),
            url: search_url,
        }),
    }
    let needle = fold(q);
    let hits = |title: &str, url: &str| fold(title).contains(&needle) || fold(url).contains(&needle);
    rows.extend(
        tabs.iter()
            .filter(|t| hits(t.title, t.url))
            .take(MAX_TABS)
            .map(|t| SearchRow::Tab(t.id)),
    );
    rows.extend(
        history
            .iter()
            .filter(|h| !tabs.iter().any(|t| t.url == h.url) && hits(&h.title, &h.url))
            .take(MAX_HISTORY)
            .map(|h| SearchRow::History {
                url: h.url.clone(),
                title: h.title.clone(),
            }),
    );
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TabId;
    use crate::store::HistoryEntry;
    use crate::url_input::SearchEngine;

    fn tab(id: u64, title: &'static str, url: &'static str) -> TabHit<'static> {
        TabHit {
            id: TabId(id),
            title,
            url,
        }
    }

    fn visit(url: &str, title: &str) -> HistoryEntry {
        HistoryEntry {
            url: url.into(),
            title: title.into(),
            visited_at: 0,
        }
    }

    const DDG: SearchEngine = SearchEngine::DuckDuckGo;

    #[test]
    fn empty_query_lists_recent_tabs() {
        let tabs = [tab(1, "A", "https://a.com"), tab(2, "B", "https://b.com")];
        assert_eq!(
            rank("  ", &tabs, &[], DDG),
            vec![SearchRow::Tab(TabId(1)), SearchRow::Tab(TabId(2))]
        );
    }

    #[test]
    fn url_like_query_offers_open_first() {
        let rows = rank("localhost:3000", &[], &[], DDG);
        assert_eq!(rows[0], SearchRow::Open("http://localhost:3000".into()));
        let rows = rank("github.com/x", &[], &[], DDG);
        assert_eq!(rows[0], SearchRow::Open("https://github.com/x".into()));
    }

    #[test]
    fn text_query_offers_web_search_first() {
        let rows = rank("rust gtk", &[], &[], DDG);
        assert_eq!(
            rows[0],
            SearchRow::Web {
                query: "rust gtk".into(),
                url: "https://duckduckgo.com/?q=rust+gtk".into()
            }
        );
    }

    #[test]
    fn matching_ignores_case_and_accents() {
        let tabs = [
            tab(1, "Escola de Música", "https://e.com"),
            tab(2, "Outra", "https://o.com"),
        ];
        let rows = rank("MUSICA", &tabs, &[visit("https://h.com", "École Française")], DDG);
        assert!(rows.contains(&SearchRow::Tab(TabId(1))));
        assert!(!rows.contains(&SearchRow::Tab(TabId(2))));
        let rows = rank("ecole", &[], &[visit("https://h.com", "École Française")], DDG);
        assert!(
            rows.iter()
                .any(|r| matches!(r, SearchRow::History { url, .. } if url == "https://h.com"))
        );
    }

    #[test]
    fn history_skips_urls_already_open() {
        let tabs = [tab(1, "GitHub", "https://github.com/")];
        let rows = rank(
            "github",
            &tabs,
            &[
                visit("https://github.com/", "GitHub"),
                visit("https://github.com/x", "X"),
            ],
            DDG,
        );
        let history: Vec<_> = rows.iter().filter(|r| matches!(r, SearchRow::History { .. })).collect();
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn caps_at_five_tabs_and_five_history() {
        let titles: Vec<String> = (0..9).map(|i| format!("site {i}")).collect();
        let urls: Vec<String> = (0..9).map(|i| format!("https://s{i}.com")).collect();
        let tabs: Vec<TabHit> = (0..9)
            .map(|i| TabHit {
                id: TabId(i as u64),
                title: &titles[i],
                url: &urls[i],
            })
            .collect();
        let hist: Vec<HistoryEntry> = (0..9).map(|i| visit(&format!("https://h{i}.com"), "site")).collect();
        let rows = rank("site", &tabs, &hist, DDG);
        assert_eq!(rows.iter().filter(|r| matches!(r, SearchRow::Tab(_))).count(), 5);
        assert_eq!(
            rows.iter().filter(|r| matches!(r, SearchRow::History { .. })).count(),
            5
        );
    }
}
