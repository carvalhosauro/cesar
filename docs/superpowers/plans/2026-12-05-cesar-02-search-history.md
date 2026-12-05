# Cesar — Plano 2: Busca e histórico Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Histórico por perfil, busca estilo Spotlight (`Ctrl+T`/`Ctrl+L`) com abas + histórico + web, comandos `Ctrl+K`, painel de histórico `Ctrl+Y`, zoom por site e arrastar abas/fixados.

**Architecture:** Toda decisão (ranking da busca, filtro de comandos, passos de zoom, mover abas) é Rust puro testado; SQLite ganha tabelas `history` e `zoom` (migração v1→v2). A UI GTK só desenha e chama: uma sobreposição (palette) substitui o `address_dialog`, e um painel lateral mostra o histórico.

**Tech Stack:** Rust, gtk4-rs, libadwaita, webkit6, rusqlite. Branch `plan-02-search-history`.

**Spec:** `docs/superpowers/specs/2026-12-04-cesar-v1-design.md` (§6.3, §6.4, §6.5, §6.6, §6.10, §6.11) + regras `ui-taste`.

## Global Constraints

- Migração SQLite: `user_version` 1 → 2 sem perder dados; banco v1 existente continua abrindo.
- Busca: até **5** abas e **5** itens de histórico; mecanismo do perfil = DuckDuckGo nesta fase.
- Atalhos: `Ctrl+T` busca (nova aba), `Ctrl+L` busca (editar aba atual), `Ctrl+K` comandos, `Ctrl+Y` histórico, `Ctrl+=`/`Ctrl++` zoom in, `Ctrl+-` zoom out, `Ctrl+0` zoom 100%. Todos capturados na fase capture (como Ctrl+Tab).
- Movimento (ui-taste): sobreposições abrem a partir do gatilho em **220 ms ease-out** e fecham em **150 ms ease-in**; painel de histórico desliza da direita.
- Passos de zoom: `[0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0]`; zoom guardado por **site** (`site_key`).
- Textos: `Abas abertas`, `Histórico`, `Pesquisar “{q}”`, `Abrir {url}`, `Comandos`, `Buscar ou digitar endereço`, `Digite um comando…`, `Hoje`, `Ontem`, `Limpar histórico…`, `Última hora`, `Hoje`, `Tudo`, `Zoom {n}%`.
- Apagar histórico é irreversível: confirmação inline (rule 6), sem Desfazer.

## Review Focus

1. **Consulta com acento/maiúscula** (`"Écola"`, `"GITHUB"`) → casa com títulos/URLs sem diferenciar acento e caixa. (Task 3: `matching_ignores_case_and_accents`)
2. **Consulta que parece endereço** (`localhost:3000`, `github.com/x`) → primeira linha é "Abrir …", não "Pesquisar". (Task 3: `url_like_query_offers_open_first`)
3. **Histórico enorme** (100 mil visitas) → busca e painel limitados por SQL (`LIMIT`), sem carregar tudo. (Task 1: `search_history_is_limited`)
4. **Banco v1 existente** → abre, ganha as tabelas novas, mantém abas. (Task 1: `v1_database_migrates_to_v2`)
5. **Arrastar aba para o próprio lugar ou para dentro da pasta onde já está** → nada muda, sem duplicar. (Task 6: `move_to_same_place_is_a_no_op`)

---

### Task 1: Histórico e zoom no SQLite (migração v2)

**Files:** Modify `src/store.rs`; Test `tests/store_test.rs`

**Interfaces — Produces:**
- `pub struct HistoryEntry { pub url: String, pub title: String, pub visited_at: i64 }` (unix segundos), em `src/store.rs`
- `Store::add_visit(&mut self, url: &str, title: &str, at: i64) -> Result<(), StoreError>` — se a visita mais recente é da mesma URL há < 30 min, atualiza título/horário em vez de inserir
- `Store::search_history(&self, query: &str, limit: usize) -> Result<Vec<HistoryEntry>, StoreError>` — URLs distintas, mais recentes primeiro, `LIKE` em url/título (filtro fino de acento fica na Task 3)
- `Store::recent_history(&self, limit: usize) -> Result<Vec<HistoryEntry>, StoreError>`
- `Store::clear_history(&mut self, since: Option<i64>) -> Result<(), StoreError>` (`None` = tudo)
- `Store::zoom_for(&self, site: &str) -> Result<Option<f64>, StoreError>`, `Store::set_zoom(&mut self, site: &str, level: f64) -> Result<(), StoreError>` (1.0 apaga a linha)
- Esquema v2: `history(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visited_at INTEGER)` + índice em `visited_at`; `zoom(site TEXT PRIMARY KEY, level REAL)`. `save()` não toca nessas tabelas.

- [ ] **Step 1: Testes que falham** — `add_visit_collapses_repeat_within_30_min`, `search_history_matches_title_and_url_newest_first`, `search_history_is_limited` (insere 2000, `limit 5` → 5), `clear_history_since_keeps_older`, `zoom_roundtrip_and_reset` (`set_zoom(s,1.0)` → `zoom_for` = `None`), `v1_database_migrates_to_v2` (cria banco com esquema v1 e uma aba, abre, aba preservada, `add_visit` funciona), `save_does_not_erase_history`.
- [ ] **Step 2:** `cargo test --test store_test` → FAIL.
- [ ] **Step 3:** Implementar (migração: versão 1 → executa DDL v2 e `user_version = 2`; versão 0 → DDL v1+v2; `TABLES` da checagem passa a incluir `history`, `zoom` só para v2).
- [ ] **Step 4:** `cargo test --test store_test` → PASS (todos, incluindo os do Plano 1).
- [ ] **Step 5:** Commit `feat(store): history and per-site zoom tables (schema v2)`.

### Task 2: Gravar visitas e aplicar zoom

**Files:** Modify `src/ui/window.rs`

**Interfaces — Consumes:** Task 1. **Produces:** nada novo exposto.

- Ao `load-changed == Finished` de qualquer aba fora da janela anônima: `add_visit(uri, title, now)` (ignora `about:` e `file:`).
- Ao mudar o site da aba (`notify::uri`, `site_key` diferente) e ao criar a view: `view.set_zoom_level(zoom_for(site).unwrap_or(1.0))`.
- [ ] **Step 1:** Implementar. **Step 2:** `cargo build && cargo test` → PASS. **Step 3:** Verificação manual: visitar 3 páginas, `sqlite3 …/cesar.db "select count(*) from history"` ≥ 3. **Step 4:** Commit `feat: record visits; apply per-site zoom on load`.

### Task 3: Ranking da busca (puro)

**Files:** Create `src/search.rs`; Modify `src/lib.rs`

**Interfaces — Produces:**
- `pub enum SearchRow { Open(String) /* url normalizada */, Web { query: String, url: String }, Tab(TabId), History { url: String, title: String } }`
- `pub struct TabHit<'a> { pub id: TabId, pub title: &'a str, pub url: &'a str }`
- `pub fn fold(s: &str) -> String` — minúsculas e sem acento (NFD simples: á→a, ç→c, etc. via tabela dos caracteres latinos comuns)
- `pub fn rank(query: &str, tabs: &[TabHit], history: &[HistoryEntry], engine: SearchEngine) -> Vec<SearchRow>` — vazio: até 5 abas na ordem dada (ordem de uso); parece endereço (`normalize_input` dá http/https e não é busca): `Open` primeiro, senão `Web` primeiro; depois até 5 `Tab` cujo `fold(title)`/`fold(url)` contém `fold(query)`; depois até 5 `History` cujas URLs não estão entre as abas abertas.
- [ ] **Step 1: Testes** — `empty_query_lists_recent_tabs`, `url_like_query_offers_open_first`, `text_query_offers_web_search_first`, `matching_ignores_case_and_accents`, `history_skips_urls_already_open`, `caps_at_five_tabs_and_five_history`.
- [ ] **Step 2–4:** FAIL → implementar → `cargo test --lib search` PASS. **Step 5:** Commit `feat(search): rank tabs, history and web for the search box`.

### Task 4: Comandos (puro)

**Files:** Create `src/commands.rs`; Modify `src/lib.rs`

**Interfaces — Produces:**
- `#[derive(Clone, Copy, PartialEq, Debug)] pub enum CommandId { NewTab, EditAddress, ToggleFold, ReopenClosed, ClearLoose, History, ZoomIn, ZoomOut, ZoomReset, Reload, CopyUrl, Inspector, PinToggle, CloseTab }`
- `pub struct Command { pub id: CommandId, pub label: &'static str, pub shortcut: &'static str }`
- `pub fn all() -> &'static [Command]` (rótulos em português, atalhos da spec §6.10)
- `pub fn filter(query: &str) -> Vec<&'static Command>` — `fold` da Task 3; palavras da consulta devem todas aparecer no rótulo, em qualquer ordem.
- [ ] **Step 1: Testes** — `every_command_has_label_and_shortcut`, `filter_matches_all_words_any_order` (`"aba fechar"` → `Fechar aba`), `filter_ignores_accents` (`"historico"` → `Histórico`), `empty_query_returns_all`.
- [ ] **Step 2–5:** FAIL → implementar → PASS → commit `feat(commands): command list and filter for Ctrl+K`.

### Task 5: Passos de zoom (puro)

**Files:** Create `src/zoom.rs`; Modify `src/lib.rs`

**Interfaces — Produces:** `pub const STEPS: [f64; 13]` (Global Constraints); `pub fn step(current: f64, dir: i32) -> f64` (próximo passo acima/abaixo; valores fora da lista vão para o passo mais próximo na direção; trava nos extremos); `pub fn percent(level: f64) -> u32`.
- [ ] **Step 1: Testes** — `steps_up_and_down`, `clamps_at_ends`, `off_grid_value_snaps_in_direction` (1.05 ↑ → 1.1, 1.05 ↓ → 1.0), `percent_rounds` (0.67 → 67).
- [ ] **Step 2–5:** FAIL → implementar → PASS → commit `feat(zoom): zoom steps`.

### Task 6: Mover abas (modelo, para arrastar)

**Files:** Modify `src/model/sidebar.rs`

**Interfaces — Produces:** `Sidebar::move_tab(&mut self, tab: TabId, to: Place) -> bool` — destaca e insere em `to` (índice limitado); `Place::Pin(i)` fixa, `Place::Folder(f, i)` põe na pasta, `Place::Loose(i)` solta. Guarda desfazer (`MoveBack`).
- [ ] **Step 1: Testes** — `move_tab_reorders_loose`, `move_tab_into_folder_and_pins`, `move_to_same_place_is_a_no_op` (retorna `false`, nada duplicado), `move_tab_is_undoable`.
- [ ] **Step 2–5:** FAIL → implementar → PASS → commit `feat(model): move tabs between pins, folders and loose`.

### Task 7: Busca estilo Spotlight e comandos (UI)

**Files:** Create `src/ui/palette.rs`; Modify `src/ui/window.rs`, `src/ui/style.css`; Delete `src/ui/address_dialog.rs`

**Interfaces — Consumes:** Tasks 3, 4, 1 (`search_history(q, 5)`), `site_key`, `normalize_input`.
**Produces:** `pub enum PaletteMode { NewTab, EditCurrent, Commands }`; `pub struct Palette`; `Palette::new(on_pick: impl Fn(PalettePick) + 'static) -> Palette`; `Palette::widget(&self) -> &gtk::Widget` (vai num `gtk::Overlay` sobre a janela inteira); `Palette::open(&self, mode, initial: &str, from: &gtk::Widget)`; `Palette::close(&self)`; `pub enum PalettePick { Url(String), Tab(TabId), Command(CommandId) }`.

Comportamento:
- Caixa centralizada no topo da área da página (largura 620), cantos squircle `POPOVER_RADIUS`, fundo escurecido atrás; abre **a partir do widget `from`** (escala 0.96→1 + translação do centro do gatilho até a posição final, 220 ms ease-out), fecha de volta (150 ms ease-in).
- Campo focado ao abrir, texto inicial selecionado; seções `Abas abertas` / `Histórico`; ↑↓ percorre todas as linhas (inclusive a primeira "Pesquisar/Abrir"), Enter escolhe, Esc fecha, hover move o mesmo destaque.
- `Ctrl+K` alterna para comandos dentro da caixa aberta; `Ctrl+T` alterna para busca.
- Window: `Ctrl+T` → `open(NewTab, "", botão Nova aba)`; `Ctrl+L`/clique na barra de endereço → `open(EditCurrent, url atual, barra de endereço)`; `Ctrl+K` → `open(Commands, "", barra)`. `PalettePick::Url` abre aba nova (NewTab) ou navega (EditCurrent); `Tab` ativa; `Command` executa o mesmo caminho dos atalhos.
- [ ] **Step 1:** Implementar. **Step 2:** `cargo build && cargo test` PASS; `address_dialog.rs` removido sem referências. **Step 3:** Verificação manual: digitar `git` mostra aba GitHub e histórico; `localhost:3000` → "Abrir"; ↑↓/Enter/Esc; `Ctrl+K` → "fechar aba" executa. **Step 4:** Commit `feat(ui): Spotlight-style search and command palette`.

### Task 8: Painel de histórico `Ctrl+Y` (UI)

**Files:** Create `src/ui/history_panel.rs`; Modify `src/ui/window.rs`, `src/ui/style.css`

**Interfaces — Consumes:** Task 1 (`recent_history(500)`, `search_history(q, 500)`, `clear_history`).
**Produces:** `pub struct HistoryPanel`; `HistoryPanel::new(on_open: impl Fn(String) + 'static, on_clear: impl Fn(Option<i64>) + 'static)`; `widget()`; `show(&self, entries: Vec<HistoryEntry>)`; `hide()`; `set_entries(Vec<HistoryEntry>)`.

- Painel à direita sobre a página (360 px), desliza da direita (220 ms) e volta (150 ms); busca no topo (filtra via `search_history`); grupos `Hoje`/`Ontem`/data (`dd/MM`); cada linha: hora (tabular), favicon/letra, título + domínio; clique abre em aba nova (topo).
- Rodapé `Limpar histórico…` → troca inline por `Última hora · Hoje · Tudo` + `Cancelar`; escolher apaga e mostra toast simples `Histórico apagado`.
- Estado vazio: `Nenhuma página no histórico`.
- [ ] **Step 1–2:** Implementar; `cargo build && cargo test` PASS. **Step 3:** Manual: `Ctrl+Y` abre/fecha animado; busca; limpar última hora. **Step 4:** Commit `feat(ui): history panel`.

### Task 9: Zoom por site (UI)

**Files:** Modify `src/ui/window.rs`

- `Ctrl+=`/`Ctrl++` → `step(+1)`, `Ctrl+-` → `step(-1)`, `Ctrl+0` → 1.0; aplica na view ativa, `set_zoom(site, level)`, toast simples `Zoom {n}%`. Itens de comando da Task 4 usam o mesmo caminho.
- [ ] **Step 1–2:** Implementar; build/test PASS. **Step 3:** Manual: zoom 90% num site, reabrir app → site abre em 90%; outro site em 100%. **Step 4:** Commit `feat: per-site zoom shortcuts`.

### Task 10: Arrastar abas e fixados (UI)

**Files:** Modify `src/ui/sidebar_view.rs`, `src/ui/window.rs`

**Interfaces — Consumes:** Task 6. **Produces:** `SidebarAction::Move(TabId, Place)`.
- `gtk::DragSource` em cada linha de aba e fixado (conteúdo `u64` do `TabId`, ícone de arraste = favicon); `gtk::DropTarget` na grade de fixados (→ `Place::Pin(i)` pelo ponto de soltura), em cada pasta (→ `Place::Folder(f, fim)`), entre abas soltas (→ `Place::Loose(i)`). Indicador de soltura: linha de 2 px accent onde vai cair.
- Toast com Desfazer `Aba movida`.
- [ ] **Step 1–2:** Implementar; build/test PASS. **Step 3:** Manual: arrastar aba para fixados, para pasta, reordenar. **Step 4:** Commit `feat(ui): drag tabs and pins`.

### Task 11: Revisão final do branch

- Pacote de revisão + revisor novo (como no Plano 1); correções críticas/importantes com teste que falha antes.
