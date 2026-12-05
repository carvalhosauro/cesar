//! Converts EasyList/Adblock Plus filter syntax into WebKit content-blocker rules
//! (the Safari JSON format that `WebKitUserContentFilterStore` compiles).
//!
//! Supported: network rules (`||`, `|`, `*`, `^`, `@@` exceptions) with the options
//! third-party, resource types and domain=; element hiding (`##`) generic and per domain.
//! Everything WebKit cannot express (regex rules, scriptlets, `#?#`, `$csp`, `$redirect`,
//! `$popup`, mixed include/exclude domains, non-ASCII patterns…) is skipped.

use serde::Serialize;

/// Selectors joined into one generic `css-display-none` rule.
const SELECTORS_PER_RULE: usize = 250;
/// URL scheme + optional subdomains, for `||host` patterns.
const DOMAIN_ANCHOR: &str = "^[^:]+://+([^:/]+\\.)?";
/// What `^` (separator) matches.
const SEPARATOR: &str = "[/:?=&]";

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Rule {
    pub trigger: Trigger,
    pub action: Action,
}

#[derive(Serialize, Debug, Clone, PartialEq, Default)]
pub struct Trigger {
    #[serde(rename = "url-filter")]
    pub url_filter: String,
    #[serde(rename = "resource-type", skip_serializing_if = "Option::is_none")]
    pub resource_type: Option<Vec<String>>,
    #[serde(rename = "load-type", skip_serializing_if = "Option::is_none")]
    pub load_type: Option<Vec<String>>,
    #[serde(rename = "if-domain", skip_serializing_if = "Option::is_none")]
    pub if_domain: Option<Vec<String>>,
    #[serde(rename = "unless-domain", skip_serializing_if = "Option::is_none")]
    pub unless_domain: Option<Vec<String>>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Action {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selector: Option<String>,
}

fn action(kind: &str, selector: Option<String>) -> Action {
    Action {
        kind: kind.to_string(),
        selector,
    }
}

/// Converts a whole filter list. Order: blocking rules, element hiding, then exceptions
/// (`ignore-previous-rules` only cancels rules listed before it).
pub fn convert(text: &str) -> Vec<Rule> {
    let mut blocks = Vec::new();
    let mut exceptions = Vec::new();
    let mut generic = Vec::new();
    let mut scoped = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('!') || line.starts_with('[') || !line.is_ascii() {
            continue;
        }
        if ["#@#", "#?#", "#$#", "#%#", "##+js", "##^"]
            .iter()
            .any(|m| line.contains(m))
        {
            continue;
        }
        if let Some((domains, selector)) = line.split_once("##") {
            if selector.is_empty() {
                continue;
            }
            if domains.is_empty() {
                generic.push(selector.to_string());
            } else if let Some((ifd, unless)) = parse_domains(domains, ',') {
                scoped.push(Rule {
                    trigger: Trigger {
                        url_filter: ".*".into(),
                        if_domain: ifd,
                        unless_domain: unless,
                        ..Default::default()
                    },
                    action: action("css-display-none", Some(selector.to_string())),
                });
            }
            continue;
        }
        let (is_exception, body) = match line.strip_prefix("@@") {
            Some(rest) => (true, rest),
            None => (false, line),
        };
        let Some(trigger) = network_trigger(body) else { continue };
        if is_exception {
            exceptions.push(Rule {
                trigger,
                action: action("ignore-previous-rules", None),
            });
        } else {
            blocks.push(Rule {
                trigger,
                action: action("block", None),
            });
        }
    }
    let mut rules = blocks;
    for chunk in generic.chunks(SELECTORS_PER_RULE) {
        rules.push(Rule {
            trigger: Trigger {
                url_filter: ".*".into(),
                ..Default::default()
            },
            action: action("css-display-none", Some(chunk.join(", "))),
        });
    }
    rules.extend(scoped);
    rules.extend(exceptions);
    rules
}

#[expect(
    clippy::expect_used,
    reason = "Rule holds only strings and enums; serializing it cannot fail"
)]
pub fn to_json(rules: &[Rule]) -> String {
    serde_json::to_string(rules).expect("rules always serialize")
}

/// `a.com|~b.com` → (if-domain, unless-domain). Mixing both is not expressible: `None`.
type Domains = (Option<Vec<String>>, Option<Vec<String>>);

fn parse_domains(list: &str, sep: char) -> Option<Domains> {
    let mut include = Vec::new();
    let mut exclude = Vec::new();
    for d in list.split(sep).map(str::trim).filter(|d| !d.is_empty()) {
        match d.strip_prefix('~') {
            Some(x) => exclude.push(format!("*{}", x.to_ascii_lowercase())),
            None => include.push(format!("*{}", d.to_ascii_lowercase())),
        }
    }
    match (include.is_empty(), exclude.is_empty()) {
        (false, false) => None,
        (true, true) => Some((None, None)),
        (false, true) => Some((Some(include), None)),
        (true, false) => Some((None, Some(exclude))),
    }
}

fn resource_type(option: &str) -> Option<&'static str> {
    Some(match option {
        "script" => "script",
        "image" => "image",
        "stylesheet" => "style-sheet",
        "font" => "font",
        "media" => "media",
        "xmlhttprequest" => "raw",
        "subdocument" | "document" => "document",
        "websocket" => "websocket",
        "ping" => "ping",
        "other" => "other",
        _ => return None,
    })
}

fn network_trigger(body: &str) -> Option<Trigger> {
    let (pattern, options) = match body.rfind('$') {
        Some(i) => (&body[..i], Some(&body[i + 1..])),
        None => (body, None),
    };
    if pattern.len() > 1 && pattern.starts_with('/') && pattern.ends_with('/') {
        return None; // regex rules: WebKit's regex dialect is too limited to translate safely
    }
    let mut trigger = Trigger {
        url_filter: url_filter(pattern),
        ..Default::default()
    };
    let mut types = Vec::new();
    for opt in options
        .into_iter()
        .flat_map(|o| o.split(','))
        .map(str::trim)
        .filter(|o| !o.is_empty())
    {
        match opt {
            "third-party" | "3p" => trigger.load_type = Some(vec!["third-party".into()]),
            "~third-party" | "1p" | "first-party" => trigger.load_type = Some(vec!["first-party".into()]),
            "match-case" | "important" | "all" => {}
            _ if opt.starts_with("domain=") => {
                let (ifd, unless) = parse_domains(&opt["domain=".len()..], '|')?;
                trigger.if_domain = ifd;
                trigger.unless_domain = unless;
            }
            _ => types.push(resource_type(opt)?.to_string()),
        }
    }
    if !types.is_empty() {
        trigger.resource_type = Some(types);
    }
    Some(trigger)
}

fn url_filter(pattern: &str) -> String {
    let (mut out, mut rest) = if let Some(r) = pattern.strip_prefix("||") {
        (DOMAIN_ANCHOR.to_string(), r)
    } else if let Some(r) = pattern.strip_prefix('|') {
        ("^".to_string(), r)
    } else {
        (String::new(), pattern)
    };
    let end_anchor = rest.ends_with('|');
    if end_anchor {
        rest = &rest[..rest.len() - 1];
    }
    for c in rest.chars() {
        match c {
            '*' => out.push_str(".*"),
            '^' => out.push_str(SEPARATOR),
            '.' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '\\' | '$' | '|' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    if end_anchor {
        out.push('$');
    }
    if out.is_empty() { ".*".to_string() } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;
    use regex::Regex;

    fn one(line: &str) -> Rule {
        let rules = convert(line);
        assert_eq!(rules.len(), 1, "expected one rule for {line:?}, got {rules:?}");
        rules.into_iter().next().unwrap()
    }

    fn blocks(rule: &Rule, url: &str) -> bool {
        Regex::new(&rule.trigger.url_filter).unwrap().is_match(url)
    }

    #[test]
    fn domain_anchor_matches_domain_and_subdomains_only() {
        let r = one("||ads.example.com^");
        assert_eq!(r.action.kind, "block");
        assert!(blocks(&r, "https://ads.example.com/x.js"));
        assert!(blocks(&r, "https://cdn.ads.example.com/x.js"));
        assert!(!blocks(&r, "https://notads.example.com/x.js"));
        assert!(!blocks(&r, "https://example.com/ads.example.com/"));
    }

    #[test]
    fn plain_pattern_matches_anywhere_and_escapes_dots() {
        let r = one("/banner/ads.");
        assert!(blocks(&r, "https://site.com/banner/ads.png"));
        assert!(!blocks(&r, "https://site.com/banner/adsXpng"));
    }

    #[test]
    fn start_end_anchors_and_wildcards() {
        let r = one("|https://track.*/pixel.gif|");
        assert!(blocks(&r, "https://track.io/a/pixel.gif"));
        assert!(!blocks(&r, "https://x.com/?u=https://track.io/a/pixel.gif"));
        assert!(!blocks(&r, "https://track.io/a/pixel.gif?x=1"));
    }

    #[test]
    fn separator_caret_in_the_middle() {
        let r = one("||example.com^ads^");
        assert!(blocks(&r, "https://example.com/ads/1"));
        assert!(!blocks(&r, "https://example.com/adsx"));
    }

    #[test]
    fn options_map_to_trigger_fields() {
        let r = one("||t.com^$third-party,script,image");
        assert_eq!(r.trigger.load_type, Some(vec!["third-party".to_string()]));
        assert_eq!(
            r.trigger.resource_type,
            Some(vec!["script".to_string(), "image".to_string()])
        );
        let r = one("||t.com^$domain=a.com|b.org");
        assert_eq!(
            r.trigger.if_domain,
            Some(vec!["*a.com".to_string(), "*b.org".to_string()])
        );
        let r = one("||t.com^$domain=~a.com");
        assert_eq!(r.trigger.unless_domain, Some(vec!["*a.com".to_string()]));
    }

    #[test]
    fn exceptions_become_ignore_previous_rules_and_go_last() {
        let rules = convert("@@||good.com^\n||bad.com^");
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].action.kind, "block");
        assert_eq!(rules[1].action.kind, "ignore-previous-rules");
    }

    #[test]
    fn element_hiding_generic_and_per_domain() {
        let rules = convert("##.ad-banner\n##.sponsored\nexample.com,news.org##.promo");
        let generic: Vec<_> = rules.iter().filter(|r| r.trigger.if_domain.is_none()).collect();
        assert_eq!(generic.len(), 1);
        assert_eq!(generic[0].action.kind, "css-display-none");
        assert_eq!(generic[0].action.selector.as_deref(), Some(".ad-banner, .sponsored"));
        let scoped: Vec<_> = rules.iter().filter(|r| r.trigger.if_domain.is_some()).collect();
        assert_eq!(
            scoped[0].trigger.if_domain,
            Some(vec!["*example.com".to_string(), "*news.org".to_string()])
        );
        assert_eq!(scoped[0].action.selector.as_deref(), Some(".promo"));
    }

    #[test]
    fn unsupported_lines_are_skipped() {
        let text = "! comment\n[Adblock Plus 2.0]\n\nexample.com#@#.promo\n##+js(abort)\nsite.com#?#div:has(.x)\n\
                    ||x.com^$csp=script-src\n||x.com^$redirect=noop.js\n/ads[0-9]+/\n||x.com^$domain=a.com|~b.a.com\n\
                    ||x.com^$popup\n||exämple.com^";
        assert!(convert(text).is_empty(), "{:?}", convert(text));
    }

    #[test]
    fn json_uses_webkit_field_names() {
        let json = to_json(&convert("||t.com^$third-party"));
        assert!(json.contains("\"url-filter\""));
        assert!(json.contains("\"load-type\":[\"third-party\"]"));
        assert!(json.contains("\"type\":\"block\""));
        assert!(!json.contains("null"));
    }
}
