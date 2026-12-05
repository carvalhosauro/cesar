//! The list of profiles (`profiles.json`): each profile has its own data directory,
//! session, history and settings. One Space per profile.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::text::fold;
use crate::url_input::SearchEngine;

const MAX_ID_LEN: usize = 32;
pub const DEFAULT_ID: &str = "pessoal";
/// Folder of the agent window's profile. `slug` collapses dash runs, so no profile
/// name can ever produce this id (a user's own "Agente" profile is `agente`).
pub const AGENT_ID: &str = "cesar--agente";

/// (hex, name) of the colours a profile can use.
pub const COLORS: [(&str, &str); 6] = [
    ("#0A84FF", "Azul"),
    ("#FF9F0A", "Laranja"),
    ("#30D158", "Verde"),
    ("#FF375F", "Rosa"),
    ("#64D2FF", "Ciano"),
    ("#AC8E68", "Areia"),
];

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum BlockLevel {
    Standard,
    Strict,
    Off,
}

impl BlockLevel {
    pub fn label(self) -> &'static str {
        match self {
            BlockLevel::Standard => "Padrão",
            BlockLevel::Strict => "Rígido",
            BlockLevel::Off => "Desligado",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub color: String,
    pub engine: SearchEngine,
    pub block: BlockLevel,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Profiles {
    pub list: Vec<Profile>,
    /// Profile opened last (reopened at startup).
    pub last: String,
}

/// Directory-safe id from a name: folded, `[a-z0-9]` kept, runs of anything else → `-`.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in fold(name).chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed: String = out.trim_matches('-').chars().take(MAX_ID_LEN).collect();
    let trimmed = trimmed.trim_end_matches('-').to_string();
    if trimmed.is_empty() { "perfil".into() } else { trimmed }
}

/// `[a-z0-9-]{1,32}` — the same rule `profile_paths` enforces.
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

impl Profiles {
    pub fn default_set() -> Profiles {
        Profiles {
            list: vec![Profile {
                id: DEFAULT_ID.into(),
                name: "Pessoal".into(),
                color: COLORS[0].0.into(),
                engine: SearchEngine::DuckDuckGo,
                block: BlockLevel::Standard,
            }],
            last: DEFAULT_ID.into(),
        }
    }

    /// Reads the list. A missing file gives the default set; a file that cannot be read
    /// or parsed is moved to `<name>.bak` first (never overwritten in place).
    pub fn load(path: &Path) -> Profiles {
        let parsed = match std::fs::read(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Self::default_set(),
            Err(_) => None,
            Ok(bytes) => String::from_utf8(bytes)
                .ok()
                .and_then(|text| serde_json::from_str::<Profiles>(&text).ok())
                .map(Profiles::sanitized)
                .filter(|p| !p.list.is_empty()),
        };
        parsed.unwrap_or_else(|| {
            let mut bak = path.as_os_str().to_owned();
            bak.push(".bak");
            let _ = std::fs::rename(path, bak);
            Self::default_set()
        })
    }

    /// Writes atomically (temp file + rename), so a crash never leaves a half-written list.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self).map_err(std::io::Error::other)?)?;
        std::fs::rename(&tmp, path)
    }

    /// Drops entries whose id is not a safe directory name or repeats an earlier one
    /// (a hand-edited file), and points `last` at a profile that exists.
    fn sanitized(mut self) -> Profiles {
        let mut seen = std::collections::HashSet::new();
        self.list
            .retain(|p| valid_id(&p.id) && p.id != AGENT_ID && seen.insert(p.id.clone()));
        if self.get(&self.last).is_none()
            && let Some(first) = self.list.first()
        {
            self.last.clone_from(&first.id);
        }
        self
    }

    pub fn get(&self, id: &str) -> Option<&Profile> {
        self.list.iter().find(|p| p.id == id)
    }

    /// Adds a profile; returns its id, or `None` for an empty name.
    pub fn create(&mut self, name: &str, color: &str, engine: SearchEngine, block: BlockLevel) -> Option<String> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let base = slug(name);
        let mut id = base.clone();
        let mut n = 2;
        while self.get(&id).is_some() {
            let suffix = format!("-{n}");
            let head = base[..base.len().min(MAX_ID_LEN - suffix.len())].trim_end_matches('-');
            id = format!("{head}{suffix}");
            n += 1;
        }
        self.list.push(Profile {
            id: id.clone(),
            name: name.into(),
            color: color.into(),
            engine,
            block,
        });
        Some(id)
    }

    pub fn update(&mut self, id: &str, name: &str, color: &str, engine: SearchEngine, block: BlockLevel) -> bool {
        let name = name.trim();
        match self.list.iter_mut().find(|p| p.id == id) {
            Some(p) if !name.is_empty() => {
                p.name = name.into();
                p.color = color.into();
                p.engine = engine;
                p.block = block;
                true
            }
            _ => false,
        }
    }

    /// Removes a profile (never the last one). Returns the profile now active.
    pub fn delete(&mut self, id: &str) -> Option<String> {
        if self.list.len() <= 1 || self.get(id).is_none() {
            return None;
        }
        self.list.retain(|p| p.id != id);
        if self.last == id {
            self.last = self.list[0].id.clone();
        }
        Some(self.last.clone())
    }

    /// Profiles whose name contains `query` (case and accents ignored).
    pub fn search(&self, query: &str) -> Vec<&Profile> {
        let q = fold(query.trim());
        self.list.iter().filter(|p| fold(&p.name).contains(&q)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::url_input::SearchEngine;

    #[test]
    fn missing_or_corrupt_file_yields_default_profile() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.json");
        let p = Profiles::load(&path);
        assert_eq!(p.list.len(), 1);
        assert_eq!(p.list[0].id, "pessoal");
        assert_eq!(p.last, "pessoal");
        std::fs::write(&path, "{ not json").unwrap();
        let p = Profiles::load(&path);
        assert_eq!(p.list[0].id, "pessoal");
        assert!(dir.path().join("profiles.json.bak").exists());
    }

    #[test]
    fn unreadable_file_is_kept_as_bak_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.json");
        std::fs::write(&path, [0xff, 0xfe, 0x00, 0x7b]).unwrap(); // not UTF-8
        let p = Profiles::load(&path);
        assert_eq!(p.list[0].id, "pessoal");
        assert_eq!(
            std::fs::read(dir.path().join("profiles.json.bak")).unwrap(),
            [0xff, 0xfe, 0x00, 0x7b]
        );
    }

    #[test]
    fn invalid_and_duplicate_ids_are_dropped_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.json");
        let entry =
            |id: &str| format!(r##"{{"id":"{id}","name":"{id}","color":"#0A84FF","engine":"Google","block":"Off"}}"##);
        std::fs::write(
            &path,
            format!(
                r#"{{"list":[{},{},{},{}],"last":"../x"}}"#,
                entry("../x"),
                entry("trabalho"),
                entry("trabalho"),
                entry("Maiusculo")
            ),
        )
        .unwrap();
        let p = Profiles::load(&path);
        let ids: Vec<&str> = p.list.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["trabalho"]);
        assert_eq!(p.last, "trabalho");
    }

    #[test]
    fn slug_handles_other_alphabets_and_decomposed_input() {
        assert_eq!(slug("Łódź"), "lodz");
        assert_eq!(slug("A\u{301}gil"), "agil");
        assert_eq!(slug("Straße"), "strasse");
    }

    #[test]
    fn truncated_duplicate_id_has_no_double_dash() {
        let mut p = Profiles::default_set();
        let name = format!("{} bbbb", "a".repeat(29));
        p.create(&name, "#30D158", SearchEngine::DuckDuckGo, BlockLevel::Standard)
            .unwrap();
        let second = p
            .create(&name, "#30D158", SearchEngine::DuckDuckGo, BlockLevel::Standard)
            .unwrap();
        assert!(!second.contains("--"), "{second}");
        assert!(second.len() <= 32);
    }

    #[test]
    fn agent_id_cannot_collide_with_user_profiles() {
        // slug() collapses dash runs, so no name can ever produce the agent's id…
        for name in ["Agente", "cesar--agente", "Cesar Agente", "cesar agente"] {
            assert_ne!(slug(name), AGENT_ID);
        }
        // …and a user's own "Agente" profile (id `agente`) is kept as a normal profile.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.json");
        let mut p = Profiles::default_set();
        let id = p
            .create("Agente", "#30D158", SearchEngine::DuckDuckGo, BlockLevel::Standard)
            .unwrap();
        assert_eq!(id, "agente");
        p.save(&path).unwrap();
        assert!(Profiles::load(&path).get("agente").is_some());
        assert!(crate::profile::profile_paths(dir.path(), dir.path(), AGENT_ID).is_ok());
    }

    #[test]
    fn save_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.json");
        Profiles::default_set().save(&path).unwrap();
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, ["profiles.json"]);
    }

    #[test]
    fn roundtrip_save_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.json");
        let mut p = Profiles::default_set();
        let id = p
            .create("Trabalho", "#FF9F0A", SearchEngine::Google, BlockLevel::Strict)
            .unwrap();
        p.last = id.clone();
        p.save(&path).unwrap();
        assert_eq!(Profiles::load(&path), p);
    }

    #[test]
    fn ids_are_slugged_and_unique() {
        let mut p = Profiles::default_set();
        assert_eq!(
            p.create(
                "Trabalho Ágil",
                "#30D158",
                SearchEngine::DuckDuckGo,
                BlockLevel::Standard
            )
            .unwrap(),
            "trabalho-agil"
        );
        assert_eq!(
            p.create("Trabalho", "#30D158", SearchEngine::DuckDuckGo, BlockLevel::Standard)
                .unwrap(),
            "trabalho"
        );
        assert_eq!(
            p.create("Trabalho", "#30D158", SearchEngine::DuckDuckGo, BlockLevel::Standard)
                .unwrap(),
            "trabalho-2"
        );
        assert_eq!(slug("!!!"), "perfil");
        assert!(slug(&"a".repeat(80)).len() <= 32);
    }

    #[test]
    fn create_rejects_empty_name() {
        let mut p = Profiles::default_set();
        assert!(
            p.create("   ", "#30D158", SearchEngine::DuckDuckGo, BlockLevel::Standard)
                .is_none()
        );
    }

    #[test]
    fn delete_last_profile_is_refused() {
        let mut p = Profiles::default_set();
        assert!(p.delete("pessoal").is_none());
        assert_eq!(p.list.len(), 1);
    }

    #[test]
    fn delete_active_picks_another() {
        let mut p = Profiles::default_set();
        let t = p
            .create("Trabalho", "#FF9F0A", SearchEngine::Google, BlockLevel::Standard)
            .unwrap();
        p.last = t.clone();
        assert_eq!(p.delete(&t).as_deref(), Some("pessoal"));
        assert_eq!(p.last, "pessoal");
        assert!(p.get(&t).is_none());
    }

    #[test]
    fn search_ignores_accents() {
        let mut p = Profiles::default_set();
        p.create("Faculdade Média", "#64D2FF", SearchEngine::Kagi, BlockLevel::Off)
            .unwrap();
        assert_eq!(p.search("media").len(), 1);
        assert_eq!(p.search("").len(), 2);
    }
}
