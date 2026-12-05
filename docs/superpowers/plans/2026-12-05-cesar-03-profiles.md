# Cesar — Plano 3: Perfis e janela anônima Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Vários perfis (cada um com logins, histórico, abas e configurações próprias; um Space por perfil), seletor de perfil na lateral com busca e criação rápida, formulário de perfil, e janela anônima efêmera.

**Architecture:** A lista de perfis é um arquivo JSON global (`~/.local/share/cesar/profiles.json`) lido por um módulo puro testado. Trocar de perfil na janela salva a sessão atual e troca, dentro do estado da janela, o `Store`, o `Sidebar` e o `Engine` (nova `NetworkSession` do perfil). A janela anônima é outra janela com sessão efêmera, sem `Store`.

**Tech Stack:** Rust, gtk4-rs, libadwaita, webkit6, serde_json. Branch `plan-03-profiles`.

**Spec:** `docs/superpowers/specs/2026-12-04-cesar-v1-design.md` (§6.7, §6.8) + regras `ui-taste`.

## Global Constraints

- Perfil: `id` `[a-z0-9-]{1,32}` (gerado do nome: minúsculas, sem acento, espaços → `-`, sufixo `-2`, `-3`… se repetido), `name`, `color` (uma de 6: `#0A84FF` azul, `#FF9F0A` laranja, `#30D158` verde, `#FF375F` rosa, `#64D2FF` ciano, `#AC8E68` areia), `engine` (DuckDuckGo · Google · Kagi), `block` (Padrão · Rígido · Desligado).
- Perfil padrão existente: id `pessoal`, nome `Pessoal`, azul, DuckDuckGo, Padrão (criado se o arquivo não existe — preserva os dados atuais em `profiles/pessoal/`).
- Último perfil aberto é lembrado (`last` no JSON).
- Não dá para apagar o último perfil; apagar pede **dois cliques** ("Apagar perfil" → "Clique de novo para apagar") e remove a pasta do perfil e o cache.
- A cor do perfil pinta: anel do fixado ativo, ícone de pasta, barra de carregamento, ponto do seletor.
- `Rígido` usa as mesmas listas que `Padrão` nesta fase [decisão do Claude: listas extras ficam para depois]; `Desligado` não aplica o filtro.
- Janela anônima: `Ctrl+Shift+N` e item no seletor; `NetworkSession::new_ephemeral()`; sem `Store`, sem histórico, sem fixados/pastas persistidos; lateral em roxo escuro `#211A29` com aviso "Janela anônima · Nada é salvo no disco"; título da janela `Cesar — anônima`.
- Textos: `Perfis`, `Buscar perfil…`, `Criar perfil “{q}”`, `Criar perfil…`, `Janela anônima`, `Novo perfil`, `Editar perfil`, `Nome`, `Cor`, `Busca padrão`, `Bloqueio de anúncios`, `Criar perfil`, `Salvar`, `Cancelar`, `Apagar perfil`, `Clique de novo para apagar`.

## Review Focus

1. **Arquivo `profiles.json` ausente ou corrompido** → app abre com o perfil `pessoal` (dados atuais preservados), arquivo ruim vira `.bak`. (Task 1: `missing_or_corrupt_file_yields_default_profile`)
2. **Nome com acento/espaço/repetido** (`"Trabalho Ágil"`, dois "Trabalho") → ids `trabalho-agil`, `trabalho-2`; nunca id inválido. (Task 1: `ids_are_slugged_and_unique`)
3. **Trocar de perfil com abas carregando / avisos na tela** → sessão do perfil anterior salva antes, views antigas destruídas, nenhuma aba do perfil A aparece no B. (Task 3: verificação manual + teste do modelo de troca)
4. **Apagar o perfil ativo** → muda para outro perfil antes de apagar a pasta. (Task 1: `delete_active_picks_another`)
5. **Busca do seletor sem resultado** → oferece "Criar perfil “texto”"; setas alcançam todas as linhas incluindo "Criar perfil…" e "Janela anônima". (Task 4)

---

### Task 1: Lista de perfis (puro + arquivo)

**Files:** Create `src/profiles.rs`; Modify `src/lib.rs`, `src/url_input.rs` (exportar nada novo); Test: `#[cfg(test)]` em `profiles.rs`

**Interfaces — Produces:**
- `#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)] pub enum BlockLevel { Standard, Strict, Off }`
- `SearchEngine` ganha `Serialize, Deserialize` (em `url_input.rs`).
- `#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)] pub struct Profile { pub id: String, pub name: String, pub color: String, pub engine: SearchEngine, pub block: BlockLevel }`
- `#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)] pub struct Profiles { pub list: Vec<Profile>, pub last: String }`
- `pub const COLORS: [(&str, &str); 6]` (hex, nome)
- `impl Profiles { pub fn load(path: &Path) -> Profiles; pub fn save(&self, path: &Path) -> std::io::Result<()>; pub fn default_set() -> Profiles; pub fn create(&mut self, name: &str, color: &str, engine: SearchEngine, block: BlockLevel) -> Option<String> /* id; None se nome vazio */; pub fn update(&mut self, id: &str, name: &str, color: &str, engine: SearchEngine, block: BlockLevel) -> bool; pub fn delete(&mut self, id: &str) -> Option<String> /* novo ativo se era o ativo; None se é o último ou não existe */; pub fn get(&self, id: &str) -> Option<&Profile>; pub fn search(&self, query: &str) -> Vec<&Profile> /* fold, contém */ }`
- `pub fn slug(name: &str) -> String` (fold, `[a-z0-9]` mantidos, resto → `-`, colapsa `-`, corta em 32, vazio → `perfil`)
- [ ] **Step 1: Testes** — `missing_or_corrupt_file_yields_default_profile` (corrompido → `.bak`), `roundtrip_save_load`, `ids_are_slugged_and_unique`, `create_rejects_empty_name`, `delete_last_profile_is_refused`, `delete_active_picks_another`, `search_ignores_accents`.
- [ ] **Step 2–4:** FAIL → implementar → `cargo test --lib profiles` PASS. **Step 5:** Commit `feat(profiles): profile list file with create/update/delete`.

### Task 2: Factory e filtro por perfil + janela anônima no factory

**Files:** Modify `src/webkit_factory.rs`, `src/ui/window.rs`

**Interfaces — Produces:** `WebKitFactory::ephemeral() -> Self` (sessão `NetworkSession::new_ephemeral()`); `WebKitFactory::set_blocking(&self, on: bool)` (Desligado → remove/não aplica filtro nas views novas; `apply_filter` respeita).
- [ ] **Step 1–2:** Implementar; `cargo build && cargo test` PASS. **Step 3:** Commit `feat: ephemeral sessions and per-profile blocking in the factory`.

### Task 3: Trocar de perfil na janela

**Files:** Modify `src/ui/window.rs`, `src/ui/sidebar_view.rs`, `src/ui/metrics.rs`

**Interfaces — Consumes:** Task 1, 2. **Produces:** `fn switch_profile(inner: &Shared, id: &str)` (salva sessão atual → fecha toasts/menus → remove todas as views do stack → novo `Store::open_and_load(paths(id).db)`, novo `Engine::new(WebKitFactory::new(paths))` com bloqueio do perfil → zera ícones/last_used → aplica cor → `refresh`; grava `last`). `SidebarView::set_accent(&self, rgba: gdk::RGBA)` (cor usada no anel do fixado, ícone de pasta, ponto do seletor); a barra de carregamento recebe a cor via CSS provider dinâmico. O mecanismo de busca do perfil substitui o `DuckDuckGo` fixo na palette.
- [ ] **Step 1–2:** Implementar; build/test PASS. **Step 3:** Manual: criar perfil "Trabalho", logar num site, voltar para Pessoal → não logado; fechar e reabrir → abre no último perfil. **Step 4:** Commit `feat: switch profiles in the window`.

### Task 4: Seletor de perfil (UI)

**Files:** Create `src/ui/profile_menu.rs`; Modify `src/ui/sidebar_view.rs`, `src/ui/window.rs`

**Interfaces — Produces:** botão no rodapé da lateral (ponto colorido + nome + seta ↑; dobrada: só o ponto) que abre um popover **para cima**, crescendo do botão: campo `Buscar perfil…` focado; linhas de perfis (ponto, nome, "busca · bloqueio", ✓ no atual, lápis de editar no hover); `Criar perfil “q”` quando a busca não acha; rodapé `Criar perfil…` e `Janela anônima  Ctrl+Shift+N`. ↑↓ percorrem todas as linhas, Enter ativa, Esc fecha. `SidebarAction::ProfileMenu`.
- [ ] **Step 1–2:** Implementar; build/test PASS. **Step 3:** Manual: setas chegam em todas as linhas; "Criar perfil “x”" abre o formulário com o nome. **Step 4:** Commit `feat(ui): profile switcher`.

### Task 5: Formulário de perfil (UI)

**Files:** Create `src/ui/profile_form.rs`; Modify `src/ui/window.rs`

- Diálogo que cresce do botão do seletor (mesma animação da palette), cantos `DIALOG_RADIUS`: avatar com a inicial na cor escolhida; `Nome` (focado); `Cor` (6 bolinhas, rádio); `Busca padrão` e `Bloqueio de anúncios` (segmentados); `Criar perfil`/`Salvar` desabilitado com nome vazio; em edição, `Apagar perfil` (dois cliques, desabilitado no último perfil). Criar → troca para o perfil novo e toast `Perfil “X” criado`; salvar → toast `Perfil salvo`; apagar → troca de perfil se preciso, apaga pastas, toast `Perfil apagado`.
- [ ] **Step 1–2:** Implementar; build/test PASS. **Step 3:** Manual: criar, editar cor (anel e barra mudam), apagar com dois cliques. **Step 4:** Commit `feat(ui): profile form`.

### Task 6: Janela anônima

**Files:** Modify `src/ui/window.rs`, `src/main.rs`, `src/ui/style.css`

**Interfaces — Produces:** `pub enum WindowKind { Normal, Incognito }`; `build_window(app, kind)`.
- `Ctrl+Shift+N` e o item do seletor abrem uma janela anônima nova (não reaproveita); `main.rs` continua apresentando a janela normal existente. Na anônima: factory efêmero, sem `Store`, `record_visit` desligado, sem seletor de perfil, classe CSS `incognito` (lateral `#211A29`) e aviso no topo da lateral; fechar a janela descarta tudo.
- [ ] **Step 1–2:** Implementar; build/test PASS. **Step 3:** Manual: logar num site na anônima, fechar, abrir outra anônima → não logado; histórico do perfil não ganhou visitas. **Step 4:** Commit `feat: incognito window`.

### Task 7: Revisão final do branch

- Pacote de revisão + revisor novo; correções críticas/importantes com teste que falha antes.
