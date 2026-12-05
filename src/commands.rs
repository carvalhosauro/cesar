//! Commands listed in the Ctrl+K palette, with the shortcut that runs each one.

use crate::search::fold;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CommandId {
    NewTab,
    EditAddress,
    ToggleFold,
    ReopenClosed,
    ClearLoose,
    History,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Reload,
    CopyUrl,
    Inspector,
    PinToggle,
    CloseTab,
}

pub struct Command {
    pub id: CommandId,
    pub label: &'static str,
    pub shortcut: &'static str,
}

const COMMANDS: [Command; 14] = [
    Command {
        id: CommandId::NewTab,
        label: "Nova aba",
        shortcut: "Ctrl+T",
    },
    Command {
        id: CommandId::EditAddress,
        label: "Editar endereço",
        shortcut: "Ctrl+L",
    },
    Command {
        id: CommandId::CloseTab,
        label: "Fechar aba",
        shortcut: "Ctrl+W",
    },
    Command {
        id: CommandId::ReopenClosed,
        label: "Desfazer última ação",
        shortcut: "Ctrl+Shift+T",
    },
    Command {
        id: CommandId::PinToggle,
        label: "Fixar ou desafixar aba",
        shortcut: "Ctrl+D",
    },
    Command {
        id: CommandId::ClearLoose,
        label: "Limpar abas não fixadas",
        shortcut: "—",
    },
    Command {
        id: CommandId::ToggleFold,
        label: "Dobrar ou expandir a lateral",
        shortcut: "Ctrl+S",
    },
    Command {
        id: CommandId::History,
        label: "Histórico",
        shortcut: "Ctrl+Y",
    },
    Command {
        id: CommandId::Reload,
        label: "Recarregar página",
        shortcut: "Ctrl+R",
    },
    Command {
        id: CommandId::CopyUrl,
        label: "Copiar endereço",
        shortcut: "Ctrl+Shift+C",
    },
    Command {
        id: CommandId::ZoomIn,
        label: "Aumentar zoom",
        shortcut: "Ctrl+=",
    },
    Command {
        id: CommandId::ZoomOut,
        label: "Diminuir zoom",
        shortcut: "Ctrl+-",
    },
    Command {
        id: CommandId::ZoomReset,
        label: "Zoom 100%",
        shortcut: "Ctrl+0",
    },
    Command {
        id: CommandId::Inspector,
        label: "Ferramentas de desenvolvedor",
        shortcut: "F12",
    },
];

pub fn all() -> &'static [Command] {
    &COMMANDS
}

/// Commands whose label contains every word of `query` (any order, case and accents ignored).
pub fn filter(query: &str) -> Vec<&'static Command> {
    let words: Vec<String> = fold(query).split_whitespace().map(str::to_string).collect();
    COMMANDS
        .iter()
        .filter(|c| {
            let label = fold(c.label);
            words.iter().all(|w| label.contains(w.as_str()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_has_label_and_shortcut() {
        assert!(all().len() >= 14);
        assert!(all().iter().all(|c| !c.label.is_empty() && !c.shortcut.is_empty()));
    }

    #[test]
    fn filter_matches_all_words_any_order() {
        let found = filter("aba fechar");
        assert_eq!(found[0].id, CommandId::CloseTab);
        assert!(filter("fechar xyz").is_empty());
    }

    #[test]
    fn filter_ignores_accents() {
        assert!(filter("historico").iter().any(|c| c.id == CommandId::History));
    }

    #[test]
    fn empty_query_returns_all() {
        assert_eq!(filter("  ").len(), all().len());
    }
}
