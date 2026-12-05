# Cesar — Plano 1: Fundação Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Um Cesar que já navega: janela estilo macOS, coluna lateral com fixados, pastas e abas (modelo completo com desfazer), uma WebView por aba carregada só ao clicar, sessão salva em SQLite e restaurada ao abrir.

**Architecture:** O estado da lateral é um modelo Rust puro (`Sidebar`), 100% testado sem GTK. A UI GTK4/libadwaita só desenha o modelo e chama suas operações; o motor (`Engine`) cria WebViews sob demanda através de um trait, testável com um falso. A persistência (`Store`) salva/carrega o modelo inteiro num SQLite por perfil.

**Tech Stack:** Rust stable (≥ 1.92), gtk4-rs, libadwaita-rs, webkit6 (WebKitGTK 6.0), rusqlite, url, tempfile (testes).

**Spec:** `docs/superpowers/specs/2026-12-04-cesar-v1-design.md`

## Global Constraints

- Plataforma: Fedora 43, KDE Plasma 6, Wayland. Pacotes de sistema: `gtk4-devel libadwaita-devel webkitgtk6.0-devel sqlite-devel`.
- Crates: `gtk4` com feature `v4_14`, `libadwaita` com feature `v1_5`, `webkit6` (WebKitGTK 6.0). Versões: as mais recentes compatíveis entre si no momento do `cargo add`; travar no `Cargo.lock`.
- Botões da janela **à esquerda**, ordem macOS: decoration layout `"close,minimize,maximize:"`.
- Largura da lateral: **252 px** expandida, **72 px** dobrada. Fixados em grade de **4 colunas** (1 coluna dobrada). Margem do conteúdo **8 px**.
- **Cantos G2 (squircle)** em todo elemento arredondado: corner smoothing do Figma com suavização **0,6**; raios concêntricos (`interno = externo − espaço`, mínimo 0). Raios: janela 14 · moldura da página 6 · menus/popovers 14 · diálogos 16 · fixados 10 · abas/botões 8. Nunca `border-radius` do CSS para esses elementos (exceto o fallback da moldura, Task 6).
- Abas novas entram **no topo** das abas soltas. Pastas sempre acima de "Nova aba". Pastas têm **1 nível**.
- Textos da UI em português, exatamente: `Nova aba`, `Limpar`, `Fixe abas aqui · Ctrl+D`, `Aba fechada`, `Aba fixada`, `Desafixada — voltou para as abas`, `Desfazer`, `N abas arquivadas` / `1 aba arquivada`.
- Dados do perfil: `~/.local/share/cesar/profiles/<id>/`; cache: `~/.cache/cesar/profiles/<id>/`; configurações: `~/.config/cesar/`. Perfil padrão desta fase: id `pessoal`.
- Busca padrão: DuckDuckGo.
- Licença: MIT. Commits: Conventional Commits, terminando com as linhas de atribuição da sessão.
- Atalhos desta fase: `Ctrl+T`, `Ctrl+L`, `Ctrl+W`, `Ctrl+Shift+T`, `Ctrl+D`, `Ctrl+S`. Nunca a tecla Meta.

## Review Focus

1. **Fechar a última aba** → app mostra a área vazia, sem panic; `Ctrl+T` continua funcionando. (Task 2: `close_last_tab_leaves_no_active`)
2. **Banco ausente, corrompido ou de versão futura** → app abre com lateral vazia, guarda o arquivo ruim como `cesar.db.bak`, não trava. (Task 3: `corrupt_db_is_backed_up_and_replaced`)
3. **Texto digitado sem esquema ou com espaços** (`github.com`, `localhost:8080`, `rust gtk4`) → vira `https://…`, `http://…` ou busca no DuckDuckGo; vazio não faz nada. (Task 4)
4. **Título vazio, só espaços ou gigante** → a lateral mostra o domínio (ou a URL) e corta com reticências, nunca uma linha vazia. (Task 2: `display_title_falls_back_to_host`)
5. **Desfazer depois de outra ação** (fechar aba → abrir aba nova → Desfazer) → a aba fechada volta **e** a nova continua lá. (Task 2: `undo_close_keeps_tabs_opened_after`)

---

## File Structure

```
cesar/
  Cargo.toml
  LICENSE
  README.md
  src/
    main.rs              # adw::Application, ativa a janela
    lib.rs               # declara os módulos (testes de integração usam a lib)
    model/
      mod.rs             # pub use
      tab.rs             # TabId, Tab, display_title
      sidebar.rs         # Sidebar, Folder, FolderId, Place, operações + desfazer
    store.rs             # Store (SQLite): open/save/load
    url_input.rs         # SearchEngine, normalize_input
    profile.rs           # ProfilePaths, profile_paths, validação de id
    engine.rs            # ViewFactory, Engine<F>
    webkit_factory.rs    # WebKitFactory: implementa ViewFactory com webkit6
    ui/
      mod.rs
      squircle.rs        # geometria pura do squircle (Figma smoothing) — sem GTK
      squircle_bin.rs    # SquircleBin: widget GTK que desenha fundo/borda e recorta o filho com o squircle
      metrics.rs         # larguras, colunas, raios (constantes da Global Constraints)
      style.css          # CSS GTK do app
      window.rs          # CesarWindow: layout, atalhos, toast, ligação modelo↔engine↔store
      sidebar_view.rs    # desenha o Sidebar em widgets GTK
      address_dialog.rs  # diálogo temporário de endereço (Ctrl+T/Ctrl+L) — substituído no Plano 2
  tests/
    store_test.rs
```

---

### Task 1: Projeto, dependências e janela vazia

**Files:**
- Create: `Cargo.toml`, `LICENSE`, `README.md`, `.gitignore`, `src/main.rs`, `src/lib.rs`

**Interfaces:**
- Produces: binário `cesar`; crate lib `cesar` com módulos vazios declarados em `src/lib.rs` (`pub mod model; pub mod store; pub mod url_input; pub mod profile; pub mod engine; pub mod webkit_factory; pub mod ui;`), cada um criado vazio aqui para os próximos tasks preencherem.

- [ ] **Step 1: Instalar pacotes de sistema** (precisa do dono da máquina — sudo)

Run: `sudo dnf install -y gtk4-devel libadwaita-devel webkitgtk6.0-devel sqlite-devel`
Then: `pkg-config --modversion gtk4 libadwaita-1 webkitgtk-6.0`
Expected: três versões impressas, sem "not found".

- [ ] **Step 2: Criar o repositório e o crate**

```bash
cd ~/repo/me/cesar && git init && cargo init --name cesar
cargo add gtk4 --rename gtk --features v4_14
cargo add libadwaita --rename adw --features v1_5
cargo add webkit6 rusqlite url
cargo add --dev tempfile
```
`.gitignore`: `/target`. `LICENSE`: MIT, ano 2026. `README.md`: uma linha descrevendo o projeto + como compilar (Step 1 + `cargo run`).

- [ ] **Step 3: `src/main.rs` abre uma `adw::ApplicationWindow` 1280×800, título "Cesar", application id `app.cesar.Cesar`**

- [ ] **Step 4: Verificar que compila e abre**

Run: `cargo build && timeout 3 cargo run; echo "exit=$?"`
Expected: build ok; `exit=124` (a janela ficou aberta até o timeout).

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "chore: scaffold cesar crate with gtk4, libadwaita and webkit6"
```

---

### Task 2: Modelo da lateral (abas, fixados, pastas, desfazer)

**Files:**
- Create: `src/model/mod.rs`, `src/model/tab.rs`, `src/model/sidebar.rs`
- Test: testes `#[cfg(test)]` dentro de `tab.rs` e `sidebar.rs`

**Interfaces:**
- Produces:
  - `#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)] pub struct TabId(pub u64);` e idem `FolderId(pub u64)`
  - `#[derive(Clone, Debug, PartialEq)] pub struct Tab { pub id: TabId, pub url: String, pub title: String }`
  - `impl Tab { pub fn display_title(&self) -> String }` — título sem espaços nas pontas; se vazio, host da URL; se não houver host, a URL. Corte em **80 caracteres** com `…`.
  - `#[derive(Clone, Debug, PartialEq)] pub struct Folder { pub id: FolderId, pub name: String, pub open: bool, pub tabs: Vec<TabId> }`
  - `#[derive(Clone, Copy, Debug, PartialEq)] pub enum Place { Pin(usize), Folder(FolderId, usize), Loose(usize) }`
  - `pub struct Sidebar` com campos públicos só-leitura via métodos: `pins() -> &[TabId]`, `folders() -> &[Folder]`, `loose() -> &[TabId]`, `active() -> Option<TabId>`, `tab(id) -> Option<&Tab>`
  - Construção: `Sidebar::new() -> Sidebar`; `Sidebar::from_parts(tabs: Vec<Tab>, pins: Vec<TabId>, folders: Vec<Folder>, loose: Vec<TabId>, active: Option<TabId>) -> Sidebar` (próximo id = maior id + 1)
  - Operações (todas `&mut self`):
    - `new_tab(&mut self, url: &str) -> TabId` — insere em `loose[0]`, ativa
    - `add_folder(&mut self, name: &str) -> FolderId` — pasta fechada, no fim das pastas
    - `move_to_folder(&mut self, tab: TabId, folder: FolderId) -> bool` — remove de onde estiver, coloca no fim da pasta
    - `activate(&mut self, id: TabId) -> bool`
    - `close(&mut self, id: TabId) -> bool` — guarda desfazer; se era a ativa, ativa a **aba seguinte na ordem visual, senão a anterior, senão nenhuma** [decisão do Claude: convenção de navegador]
    - `pin(&mut self, id: TabId) -> bool` (vai para o fim de `pins`; já fixada → `false`) / `unpin(&mut self, id: TabId) -> bool` (vai para `loose[0]`) — ambos guardam desfazer
    - `toggle_folder(&mut self, id: FolderId) -> bool`
    - `clear_loose(&mut self) -> usize` — arquiva (remove) todas as soltas, guarda desfazer, retorna quantas
    - `undo(&mut self) -> bool` — desfaz **só a última** ação que guardou desfazer, devolvendo cada aba ao seu `Place` original (índice limitado ao tamanho atual), **sem remover nada criado depois**
    - `set_title(&mut self, id: TabId, title: &str)` / `set_url(&mut self, id: TabId, url: &str)`
    - `visual_order(&self) -> Vec<TabId>` — fixados, depois abas das pastas (na ordem das pastas), depois soltas

- [ ] **Step 1: Escrever os testes que falham** (em `sidebar.rs` e `tab.rs`)

```rust
#[test] fn new_tab_goes_to_top_of_loose_and_activates() {
    let mut s = Sidebar::new();
    let a = s.new_tab("https://a.com"); let b = s.new_tab("https://b.com");
    assert_eq!(s.loose(), &[b, a]); assert_eq!(s.active(), Some(b));
}
#[test] fn close_active_activates_next_then_previous() {
    let mut s = Sidebar::new();
    let a = s.new_tab("a"); let b = s.new_tab("b"); let c = s.new_tab("c"); // loose = [c, b, a]
    s.activate(b); s.close(b); assert_eq!(s.active(), Some(a));
    s.close(a); assert_eq!(s.active(), Some(c));
}
#[test] fn close_last_tab_leaves_no_active() {
    let mut s = Sidebar::new(); let a = s.new_tab("a");
    assert!(s.close(a)); assert_eq!(s.active(), None); assert!(s.visual_order().is_empty());
    let b = s.new_tab("b"); assert_eq!(s.active(), Some(b));
}
#[test] fn pin_twice_does_not_duplicate() {
    let mut s = Sidebar::new(); let a = s.new_tab("a");
    assert!(s.pin(a)); assert!(!s.pin(a)); assert_eq!(s.pins(), &[a]); assert!(s.loose().is_empty());
}
#[test] fn unpin_returns_to_top_of_loose() {
    let mut s = Sidebar::new(); let a = s.new_tab("a"); let b = s.new_tab("b");
    s.pin(a); s.unpin(a); assert_eq!(s.loose(), &[a, b]); assert!(s.pins().is_empty());
}
#[test] fn close_tab_inside_folder() {
    let mut s = Sidebar::new(); let f = s.add_folder("Referências");
    let a = s.new_tab("a"); s.move_to_folder(a, f);
    assert!(s.close(a)); assert!(s.folders()[0].tabs.is_empty());
}
#[test] fn clear_loose_keeps_pins_and_folders_and_undo_restores() {
    let mut s = Sidebar::new(); let f = s.add_folder("F");
    let p = s.new_tab("p"); s.pin(p); let x = s.new_tab("x"); s.move_to_folder(x, f);
    let a = s.new_tab("a"); let b = s.new_tab("b");
    assert_eq!(s.clear_loose(), 2); assert!(s.loose().is_empty());
    assert_eq!(s.pins(), &[p]); assert_eq!(s.folders()[0].tabs, vec![x]);
    assert!(s.undo()); assert_eq!(s.loose(), &[b, a]);
}
#[test] fn undo_close_keeps_tabs_opened_after() {
    let mut s = Sidebar::new(); let a = s.new_tab("a"); s.close(a);
    let n = s.new_tab("n"); assert!(s.undo());
    assert!(s.tab(a).is_some()); assert!(s.tab(n).is_some());
    assert!(!s.undo()); // só a última ação
}
#[test] fn operations_on_unknown_ids_return_false() {
    let mut s = Sidebar::new();
    assert!(!s.close(TabId(99))); assert!(!s.pin(TabId(99))); assert!(!s.unpin(TabId(99)));
    assert!(!s.toggle_folder(FolderId(99))); assert!(!s.undo());
}
#[test] fn from_parts_continues_ids() {
    let t = Tab { id: TabId(7), url: "u".into(), title: "".into() };
    let mut s = Sidebar::from_parts(vec![t], vec![], vec![], vec![TabId(7)], Some(TabId(7)));
    assert_eq!(s.new_tab("x"), TabId(8));
}
// tab.rs
#[test] fn display_title_falls_back_to_host() {
    let t = Tab { id: TabId(1), url: "https://github.com/x".into(), title: "   ".into() };
    assert_eq!(t.display_title(), "github.com");
    let t = Tab { id: TabId(1), url: "about:blank".into(), title: "".into() };
    assert_eq!(t.display_title(), "about:blank");
    let t = Tab { id: TabId(1), url: "u".into(), title: "a".repeat(200) };
    assert_eq!(t.display_title().chars().count(), 80); assert!(t.display_title().ends_with('…'));
}
```

- [ ] **Step 2: Rodar e ver falhar**

Run: `cargo test --lib model`
Expected: FAIL (tipos não definidos).

- [ ] **Step 3: Implementar `tab.rs` e `sidebar.rs` com as assinaturas acima**

Desfazer: guarde `Option<UndoEntry>` privado, onde `UndoEntry = Vec<(Tab, Place)>` para fechar/limpar (reinserir) e `(TabId, Place)` para fixar/desafixar (mover de volta). Ao reinserir, insira em ordem de índice crescente, limitando o índice ao tamanho atual da lista.

- [ ] **Step 4: Rodar e ver passar**

Run: `cargo test --lib model`
Expected: todos os testes PASS.

- [ ] **Step 5: Commit**

```bash
git add src/model && git commit -m "feat(model): sidebar model with pins, folders, loose tabs and undo"
```

---

### Task 3: Persistência em SQLite

**Files:**
- Create: `src/store.rs`
- Test: `tests/store_test.rs`

**Interfaces:**
- Consumes: `Sidebar::from_parts`, getters de `Sidebar` (Task 2)
- Produces:
  - `pub struct Store`
  - `#[derive(Debug)] pub enum StoreError { Sqlite(rusqlite::Error), Io(std::io::Error) }` com `From` para os dois
  - `impl Store { pub fn open(path: &Path) -> Result<Store, StoreError>; pub fn save(&mut self, s: &Sidebar) -> Result<(), StoreError>; pub fn load(&self) -> Result<Sidebar, StoreError> }`
- Esquema (`PRAGMA user_version = 1`): `tab(id INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL)`, `pin(tab_id INTEGER, ord INTEGER)`, `folder(id INTEGER PRIMARY KEY, name TEXT, open INTEGER, ord INTEGER)`, `folder_tab(folder_id INTEGER, tab_id INTEGER, ord INTEGER)`, `loose(tab_id INTEGER, ord INTEGER)`, `meta(key TEXT PRIMARY KEY, value TEXT)` (chave `active`).
- `open`: cria pastas pai; se o arquivo não abre como SQLite, ou `user_version` > 1, ou falta tabela → renomeia para `cesar.db.bak` (substituindo um `.bak` anterior) e cria um novo. `save`: uma transação que apaga e regrava tudo.

- [ ] **Step 1: Escrever os testes que falham** (`tests/store_test.rs`, usando `tempfile::tempdir()`)

```rust
#[test] fn roundtrip_preserves_everything() {
    let dir = tempdir().unwrap(); let path = dir.path().join("p/cesar.db");
    let mut s = Sidebar::new(); let f = s.add_folder("Referências");
    let a = s.new_tab("https://a.com"); s.set_title(a, "A"); s.pin(a);
    let b = s.new_tab("https://b.com"); s.move_to_folder(b, f); s.toggle_folder(f);
    let c = s.new_tab("https://c.com");
    let mut st = Store::open(&path).unwrap(); st.save(&s).unwrap();
    let l = Store::open(&path).unwrap().load().unwrap();
    assert_eq!(l.pins(), s.pins()); assert_eq!(l.folders(), s.folders());
    assert_eq!(l.loose(), s.loose()); assert_eq!(l.active(), Some(c));
    assert_eq!(l.tab(a).unwrap().title, "A");
}
#[test] fn missing_db_loads_empty() {
    let dir = tempdir().unwrap();
    let l = Store::open(&dir.path().join("cesar.db")).unwrap().load().unwrap();
    assert!(l.visual_order().is_empty()); assert_eq!(l.active(), None);
}
#[test] fn corrupt_db_is_backed_up_and_replaced() {
    let dir = tempdir().unwrap(); let path = dir.path().join("cesar.db");
    std::fs::write(&path, b"isto nao e sqlite").unwrap();
    let l = Store::open(&path).unwrap().load().unwrap();
    assert!(l.visual_order().is_empty());
    assert_eq!(std::fs::read(dir.path().join("cesar.db.bak")).unwrap(), b"isto nao e sqlite");
}
#[test] fn future_schema_version_is_backed_up() {
    let dir = tempdir().unwrap(); let path = dir.path().join("cesar.db");
    rusqlite::Connection::open(&path).unwrap().pragma_update(None, "user_version", 99).unwrap();
    Store::open(&path).unwrap();
    assert!(dir.path().join("cesar.db.bak").exists());
}
```

- [ ] **Step 2: Rodar e ver falhar**

Run: `cargo test --test store_test`
Expected: FAIL (`Store` não existe).

- [ ] **Step 3: Implementar `src/store.rs`**

- [ ] **Step 4: Rodar e ver passar**

Run: `cargo test --test store_test`
Expected: 4 PASS.

- [ ] **Step 5: Commit**

```bash
git add src/store.rs tests/store_test.rs && git commit -m "feat(store): persist sidebar in per-profile sqlite with corrupt-db recovery"
```

---

### Task 4: Entrada de endereço e caminhos do perfil

**Files:**
- Create: `src/url_input.rs`, `src/profile.rs`
- Test: `#[cfg(test)]` em cada arquivo

**Interfaces:**
- Produces:
  - `#[derive(Clone, Copy, Debug, PartialEq)] pub enum SearchEngine { DuckDuckGo, Google, Kagi }` com `pub fn search_url(self, query: &str) -> String` → `https://duckduckgo.com/?q=…`, `https://www.google.com/search?q=…`, `https://kagi.com/search?q=…` (query codificada; espaço vira `+`)
  - `pub fn normalize_input(input: &str, engine: SearchEngine) -> Option<String>` — regras, nesta ordem: vazio/só espaços → `None`; tem esquema conhecido (`http`, `https`, `file`, `about`) → como está; `localhost` ou `localhost:porta` ou IP → `http://…`; sem espaços e com um ponto num host válido → `https://…`; senão → busca.
  - `pub struct ProfilePaths { pub data: PathBuf, pub cache: PathBuf, pub db: PathBuf }`
  - `#[derive(Debug, PartialEq)] pub enum ProfileError { InvalidId }`
  - `pub fn profile_paths(data_home: &Path, cache_home: &Path, id: &str) -> Result<ProfilePaths, ProfileError>` — `data = data_home/cesar/profiles/<id>/webkit`, `cache = cache_home/cesar/profiles/<id>`, `db = data_home/cesar/profiles/<id>/cesar.db`; `id` só aceita `[a-z0-9-]{1,32}`.

- [ ] **Step 1: Escrever os testes que falham**

```rust
#[test] fn normalizes_inputs() {
    let d = SearchEngine::DuckDuckGo;
    assert_eq!(normalize_input("github.com", d).unwrap(), "https://github.com");
    assert_eq!(normalize_input("  https://x.org/a  ", d).unwrap(), "https://x.org/a");
    assert_eq!(normalize_input("localhost:8080", d).unwrap(), "http://localhost:8080");
    assert_eq!(normalize_input("192.168.0.1", d).unwrap(), "http://192.168.0.1");
    assert_eq!(normalize_input("rust gtk4", d).unwrap(), "https://duckduckgo.com/?q=rust+gtk4");
    assert_eq!(normalize_input("about:blank", d).unwrap(), "about:blank");
    assert_eq!(normalize_input("   ", d), None);
}
#[test] fn search_urls_per_engine() {
    assert_eq!(SearchEngine::Kagi.search_url("a&b"), "https://kagi.com/search?q=a%26b");
}
#[test] fn profile_paths_layout_and_validation() {
    let p = profile_paths(Path::new("/d"), Path::new("/c"), "pessoal").unwrap();
    assert_eq!(p.db, PathBuf::from("/d/cesar/profiles/pessoal/cesar.db"));
    assert_eq!(p.data, PathBuf::from("/d/cesar/profiles/pessoal/webkit"));
    assert_eq!(p.cache, PathBuf::from("/c/cesar/profiles/pessoal"));
    assert_eq!(profile_paths(Path::new("/d"), Path::new("/c"), "../x").unwrap_err(), ProfileError::InvalidId);
}
```

- [ ] **Step 2: Rodar e ver falhar** — Run: `cargo test --lib url_input profile` — Expected: FAIL.
- [ ] **Step 3: Implementar** `src/url_input.rs` (usar `url::Url::parse` para detectar esquema e `url::form_urlencoded::byte_serialize` para a query) e `src/profile.rs`.
- [ ] **Step 4: Rodar e ver passar** — Run: `cargo test --lib url_input profile` — Expected: PASS.
- [ ] **Step 5: Commit**

```bash
git add src/url_input.rs src/profile.rs && git commit -m "feat: address input normalization and profile paths"
```

---

### Task 5: Motor de abas com carregamento sob demanda

**Files:**
- Create: `src/engine.rs`, `src/webkit_factory.rs`
- Test: `#[cfg(test)]` em `engine.rs` (com uma fábrica falsa)

**Interfaces:**
- Consumes: `TabId` (Task 2), `ProfilePaths` (Task 4)
- Produces:
  - `pub trait ViewFactory { type View: Clone; fn create(&self, url: &str) -> Self::View; }`
  - `pub struct Engine<F: ViewFactory>`; `impl<F: ViewFactory> Engine<F> { pub fn new(factory: F) -> Self; pub fn show(&mut self, id: TabId, url: &str) -> F::View; pub fn drop_view(&mut self, id: TabId) -> Option<F::View>; pub fn has_view(&self, id: TabId) -> bool; pub fn len(&self) -> usize }` — `show` só chama `create` se ainda não existe view para o `id`.
  - `pub struct WebKitFactory { session: webkit6::NetworkSession }`; `impl WebKitFactory { pub fn new(paths: &ProfilePaths) -> Self }` (cria as pastas e `NetworkSession::new(Some(data), Some(cache))`); `impl ViewFactory for WebKitFactory { type View = webkit6::WebView; … }` — cria a WebView com essa sessão e chama `load_uri(url)`.

- [ ] **Step 1: Escrever os testes que falham** (fábrica falsa conta chamadas com `Rc<Cell<usize>>`, `View = String`)

```rust
#[test] fn show_creates_view_once_per_tab() {
    let (f, calls) = CountingFactory::new(); let mut e = Engine::new(f);
    e.show(TabId(1), "a"); e.show(TabId(1), "a"); e.show(TabId(2), "b");
    assert_eq!(calls.get(), 2); assert_eq!(e.len(), 2);
}
#[test] fn tabs_never_shown_have_no_view() {
    let (f, _) = CountingFactory::new(); let mut e = Engine::new(f);
    e.show(TabId(1), "a"); assert!(!e.has_view(TabId(2)));
}
#[test] fn drop_view_then_show_recreates() {
    let (f, calls) = CountingFactory::new(); let mut e = Engine::new(f);
    e.show(TabId(1), "a"); assert!(e.drop_view(TabId(1)).is_some());
    e.show(TabId(1), "a"); assert_eq!(calls.get(), 2);
}
```

- [ ] **Step 2: Rodar e ver falhar** — Run: `cargo test --lib engine` — Expected: FAIL.
- [ ] **Step 3: Implementar `Engine` e `WebKitFactory`**
- [ ] **Step 4: Rodar e ver passar** — Run: `cargo test --lib engine` — Expected: 3 PASS; `cargo build` ok.
- [ ] **Step 5: Commit**

```bash
git add src/engine.rs src/webkit_factory.rs && git commit -m "feat(engine): lazy per-tab webviews over a per-profile network session"
```

---

### Task 5b: Cantos squircle (G2)

**Files:**
- Create: `src/ui/squircle.rs`, `src/ui/squircle_bin.rs`
- Modify: `src/ui/mod.rs` (declarar os dois módulos)
- Test: `#[cfg(test)]` em `squircle.rs`

**Interfaces:**
- Produces:
  - `#[derive(Clone, Copy, Debug, PartialEq)] pub struct Pt { pub x: f64, pub y: f64 }`
  - `#[derive(Clone, Copy, Debug, PartialEq)] pub enum Seg { MoveTo(Pt), LineTo(Pt), CubicTo(Pt, Pt, Pt), ArcTo { radius: f64, to: Pt } }` — `ArcTo` é sempre o arco menor no sentido horário
  - `pub const CORNER_SMOOTHING: f64 = 0.6;`
  - `pub fn squircle(width: f64, height: f64, radius: f64, smoothing: f64) -> Vec<Seg>` — contorno fechado, horário, começando em `MoveTo` no topo
  - `pub fn concentric(outer: f64, gap: f64) -> f64` — `(outer - gap).max(0.0)`
  - `squircle_bin.rs`: `pub fn to_gsk_path(segs: &[Seg]) -> gsk::Path` (usa `gsk::PathBuilder`: `move_to`, `line_to`, `cubic_to`, `svg_arc_to`, `close`) e o widget `SquircleBin` (subclasse de `gtk::Widget` com um filho) com `pub fn new(radius: f64) -> SquircleBin`, `set_child(Option<&impl IsA<gtk::Widget>>)`, `set_background(Option<gdk::RGBA>)`, `set_border(Option<(gdk::RGBA, f32)>)`, `set_fallback_rounded(bool)`. No `snapshot`: preenche o fundo com o caminho, faz `push_fill(path, Winding)`, desenha o filho, `pop`, depois desenha a borda com `append_stroke`. Com `fallback_rounded = true`, usa `push_rounded_clip` com o mesmo raio (G1).

Geometria por canto (algoritmo do Figma; `budget = min(width, height) / 2`, `r = radius.min(budget)`, ângulos em graus):

```text
p = min((1 + smoothing) * r, budget)
smoothing = min(smoothing, budget / r - 1)          // só se r > 0
arc_measure = 90 * (1 - smoothing)
arc_len = sin(arc_measure / 2) * r * sqrt(2)
alpha = (90 - arc_measure) / 2
p3_p4 = r * tan(alpha / 2)
beta = 45 * smoothing
c = p3_p4 * cos(beta)
d = c * tan(beta)
b = (p - arc_len - c - d) / 3
a = 2 * b
Canto superior direito, partindo de (width - p, 0):
  cubic  (+a, 0) (+a+b, 0) (+a+b+c, +d)          // relativo ao ponto de partida
  arc    raio r até (+arc_len, +arc_len)          // relativo ao ponto anterior
  cubic  (+d, +c) (+d, +b+c) (+d, +a+b+c)         // relativo ao ponto anterior → termina em (width, p)
Os outros três cantos: o mesmo, girado 90° no sentido horário.
Entre cantos: LineTo. r == 0 → retângulo (só LineTo).
```

- [ ] **Step 1: Escrever os testes que falham**

```rust
fn points(segs: &[Seg]) -> Vec<Pt> { /* todos os pontos finais e de controle */ }
#[test] fn path_is_closed_and_inside_bounds() {
    for &(w, h, r) in &[(100.0, 60.0, 14.0), (20.0, 20.0, 50.0), (300.0, 40.0, 16.0)] {
        let s = squircle(w, h, r, CORNER_SMOOTHING);
        let first = match s[0] { Seg::MoveTo(p) => p, _ => panic!() };
        assert!(dist(first, end_point(s.last().unwrap())) < 1e-9);
        assert!(points(&s).iter().all(|p| p.x >= -1e-9 && p.x <= w + 1e-9 && p.y >= -1e-9 && p.y <= h + 1e-9));
    }
}
#[test] fn smoothing_extends_corner_to_1_6_r() {
    let s = squircle(200.0, 200.0, 10.0, 0.6);
    assert_eq!(s[0], Seg::MoveTo(Pt { x: 200.0 - 16.0, y: 0.0 }));
}
#[test] fn zero_smoothing_is_a_plain_circular_corner() {
    let s = squircle(100.0, 100.0, 10.0, 0.0);
    assert!(dist(start_of_corner(&s, 0), Pt { x: 90.0, y: 0.0 }) < 1e-9);
    assert!(dist(end_of_corner(&s, 0), Pt { x: 100.0, y: 10.0 }) < 1e-9);
}
#[test] fn tangent_is_continuous_between_cubic_and_arc() {
    // direção final da 1ª cúbica == direção inicial do arco (tangente do círculo de raio r no ponto)
    let s = squircle(200.0, 200.0, 20.0, 0.6);
    assert!(angle_between(cubic_end_tangent(&s, 1), arc_start_tangent(&s, 2, 20.0)) < 1e-6);
}
#[test] fn zero_radius_is_a_rectangle() {
    assert!(squircle(10.0, 10.0, 0.0, 0.6).iter().all(|s| matches!(s, Seg::MoveTo(_) | Seg::LineTo(_))));
}
#[test] fn concentric_radii() {
    assert_eq!(concentric(14.0, 8.0), 6.0); assert_eq!(concentric(6.0, 8.0), 0.0);
}
```
(Os auxiliares `dist`, `end_point`, `start_of_corner`, `end_of_corner`, `cubic_end_tangent`, `arc_start_tangent`, `angle_between` ficam no módulo de teste.)

- [ ] **Step 2: Rodar e ver falhar** — Run: `cargo test --lib squircle` — Expected: FAIL.
- [ ] **Step 3: Implementar `squircle.rs` (algoritmo acima) e `squircle_bin.rs`**
- [ ] **Step 4: Rodar e ver passar** — Run: `cargo test --lib squircle && cargo build` — Expected: 6 PASS, build ok.
- [ ] **Step 5: Commit**

```bash
git add src/ui/squircle.rs src/ui/squircle_bin.rs src/ui/mod.rs && git commit -m "feat(ui): G2 squircle geometry and SquircleBin widget"
```

---

### Task 6: Janela e lateral (UI)

**Files:**
- Create: `src/ui/mod.rs`, `src/ui/metrics.rs`, `src/ui/style.css`, `src/ui/window.rs`, `src/ui/sidebar_view.rs`, `src/ui/address_dialog.rs`
- Modify: `src/main.rs` (usar `CesarWindow`)

**Interfaces:**
- Consumes: `Sidebar` + operações (Task 2), `Store` (Task 3), `normalize_input`, `SearchEngine`, `profile_paths` (Task 4), `Engine`, `WebKitFactory` (Task 5)
- Produces:
  - `metrics.rs`: `pub const SIDEBAR_WIDTH: i32 = 252; pub const SIDEBAR_WIDTH_FOLDED: i32 = 64; pub const PIN_COLUMNS: u32 = 4; pub const CONTENT_MARGIN: i32 = 8; pub const WINDOW_RADIUS: f64 = 14.0; pub const CONTENT_RADIUS: f64 = 6.0 /* concentric(WINDOW_RADIUS, 8) */; pub const POPOVER_RADIUS: f64 = 14.0; pub const DIALOG_RADIUS: f64 = 16.0; pub const PIN_RADIUS: f64 = 10.0; pub const ROW_RADIUS: f64 = 8.0; pub const TOAST_SECONDS: u32 = 4;`
  - Consome também `SquircleBin` (Task 5b): a moldura da página, cada fixado, cada linha de aba, os botões e o diálogo de endereço ficam dentro de um `SquircleBin` com o raio de `metrics.rs`. A moldura da página aceita a variável de ambiente `CESAR_ROUNDED_CLIP=1` → `set_fallback_rounded(true)` (para comparar desempenho na Task 8).
  - `sidebar_view.rs`: `pub struct SidebarView`; `impl SidebarView { pub fn new(on_action: impl Fn(SidebarAction) + 'static) -> Self; pub fn widget(&self) -> &gtk::Widget; pub fn render(&self, s: &Sidebar, folded: bool) }`
  - `pub enum SidebarAction { Activate(TabId), Close(TabId), Pin(TabId), Unpin(TabId), ToggleFolder(FolderId), NewTab, ClearLoose, OpenAddress }`
  - `address_dialog.rs`: `pub fn ask_address(parent: &impl IsA<gtk::Window>, initial: &str, on_submit: impl Fn(String) + 'static)` — `adw::Dialog` com um `gtk::Entry` focado; Enter envia, Esc fecha.
  - `window.rs`: `pub fn build_window(app: &adw::Application) -> adw::ApplicationWindow`

Comportamento a montar (cada item vem da spec §6.1–6.3):
- Janela sem barra de título; `gtk::WindowControls` (lado início) no topo da lateral, com decoration layout `"close,minimize,maximize:"`; a área do topo arrasta a janela (`gtk::WindowHandle`).
- Layout: lateral (`SidebarView`) + `gtk::Stack` com uma WebView por aba mostrada; o Stack fica dentro de um `SquircleBin(CONTENT_RADIUS)` com margem `CONTENT_MARGIN`. Cores, fontes e espaçamentos em `style.css` (carregado via `gtk::CssProvider`); cantos **não** vêm do CSS.
- Ordem da lateral: topo (controles · dobrar · voltar · avançar desabilitado quando `!can_go_back/forward`) → linha de endereço (domínio da aba ativa; clique = `OpenAddress`) → grade de fixados (`gtk::FlowBox`, `PIN_COLUMNS`/1 coluna dobrada; "−" no hover; vazio = `Fixe abas aqui · Ctrl+D`) → divisor → pastas (`gtk::Revealer` para expandir; dobrada: só o ícone) → divisor (se houver pastas) → `Nova aba` + `Limpar` → abas soltas. Hover de aba: botões fixar e fechar; aba ativa mantém o fechar visível.
- `render` reconstrói os widgets da lateral a partir do modelo (reconstrução completa é aceitável nesta fase).
- Atalhos (`gtk::ShortcutController` na janela): `Ctrl+T` → `ask_address` → `new_tab`; `Ctrl+L` → `ask_address` com a URL atual → `set_url` + `load_uri`; `Ctrl+W` fechar ativa; `Ctrl+Shift+T` → `undo`; `Ctrl+D` fixar/desafixar ativa; `Ctrl+S` dobra/expande (`SIDEBAR_WIDTH` ↔ `SIDEBAR_WIDTH_FOLDED`).
- Toasts (`adw::ToastOverlay`, `TOAST_SECONDS`, botão `Desfazer` → `undo`): `Aba fechada`, `Aba fixada`, `Desafixada — voltou para as abas`, `1 aba arquivada` / `N abas arquivadas`. (A spec pede 4,2 s; o `adw::Toast` só aceita segundos inteiros → 4 s.)
- WebView → modelo: sinais `notify::title` e `notify::uri` chamam `set_title`/`set_url` e re-renderizam.
- Fechar aba: `Engine::drop_view` + remover do Stack. Ativar: `Engine::show` + `Stack::set_visible_child`.
- Sem abas: o Stack mostra uma página vazia com o texto `Ctrl+T para abrir uma aba`.

- [ ] **Step 1: Implementar `metrics.rs`, `style.css`, `address_dialog.rs`, `sidebar_view.rs`, `window.rs`; trocar `main.rs` para `build_window`**

- [ ] **Step 2: Verificar que compila e que os testes continuam passando**

Run: `cargo build && cargo test`
Expected: build ok; todos os testes anteriores PASS.

- [ ] **Step 3: Verificação manual** (rodar `cargo run` e conferir cada item; registrar o resultado no corpo do commit)
  1. Botões fechar/minimizar/maximizar à esquerda; arrastar pelo topo move a janela.
  2. `Ctrl+T` → digitar `github.com` → abre `https://github.com` numa aba nova, que aparece **no topo** das soltas.
  3. `Ctrl+T` → `rust gtk4` → abre a busca do DuckDuckGo.
  4. Passar o mouse numa aba mostra fixar e fechar; fixar a manda para a grade; "−" no fixado a devolve ao topo das soltas; cada ação mostra toast com `Desfazer` que funciona.
  5. Fechar a última aba mostra `Ctrl+T para abrir uma aba`; `Ctrl+T` funciona de novo.
  6. `Ctrl+S` alterna 252 ↔ 64 px; na dobrada aparecem só ícones.
  7. `Limpar` arquiva as soltas e o toast diz quantas; `Desfazer` traz de volta.
  8. Cantos: com zoom de tela (Spectacle, ampliar 400%) o canto da moldura da página e dos fixados começa a curvar antes do ponto onde um arco comum começaria (sem "quebra" visível entre reta e curva).

- [ ] **Step 4: Commit**

```bash
git add src/ui src/main.rs && git commit -m "feat(ui): macOS-like window with sidebar, pins, folders, loose tabs and toasts"
```

---

### Task 7: Salvar e restaurar a sessão

**Files:**
- Modify: `src/ui/window.rs`

**Interfaces:**
- Consumes: `Store::open/save/load` (Task 3), `profile_paths(…, "pessoal")` (Task 4), `glib::user_data_dir()` / `glib::user_cache_dir()`

Comportamento:
- Ao iniciar: `profile_paths` com id `pessoal` → `Store::open(&paths.db)` → `load()` → `render`; **só a aba ativa** recebe `Engine::show` (as outras carregam ao clicar).
- Salvar: depois de cada mudança no modelo, agenda `save` com **500 ms** de espera (`glib::timeout_add_local_once`, cancelando o agendamento anterior); ao fechar a janela (`close-request`), salva na hora.
- Falha ao salvar: registra com `glib::g_warning!` e segue; nunca derruba o app.

- [ ] **Step 1: Implementar a ligação com o Store em `window.rs`**

- [ ] **Step 2: Rodar os testes** — Run: `cargo test` — Expected: tudo PASS.

- [ ] **Step 3: Verificação manual**
  1. Abrir 3 abas, fixar uma, fechar o app, reabrir: tudo no lugar, a ativa carregada, as outras carregam só ao clicar. (Pastas: a persistência já é coberta por `roundtrip_preserves_everything`; a UI de criar pasta chega no Plano 2.)
  2. Logar no GitHub, fechar, reabrir: continua logado (cookies do perfil `pessoal`).
  3. `echo lixo > ~/.local/share/cesar/profiles/pessoal/cesar.db`, abrir: app abre vazio e existe `cesar.db.bak`.

- [ ] **Step 4: Commit**

```bash
git add src/ui/window.rs && git commit -m "feat: save session with debounce and restore lazily on startup"
```

---

### Task 8: Fumaça nos sites principais e linha de base de memória

**Files:**
- Create: `docs/benchmarks/2026-12-plan1-baseline.md`

- [ ] **Step 1: Conferir os sites do critério de sucesso 1 da spec** — Gmail (logar, abrir um e-mail), YouTube (tocar um vídeo, tela cheia), GitHub (logar, abrir um repo). Anotar qualquer aviso de "navegador não suportado".
- [ ] **Step 2: Medir memória** — com as mesmas 10 abas (Gmail, YouTube, GitHub + 7 quaisquer) no Cesar e no Brave, somar o RSS de todos os processos de cada um: `ps -eo rss,comm | awk '/cesar|WebKit/ {s+=$1} END {print s/1024 " MB"}'` (e o equivalente com `brave`). Registrar os dois números e a data no arquivo.
- [ ] **Step 3: Medir o custo do recorte squircle na moldura** — abrir uma página longa (ex.: um README grande no GitHub), ativar o inspetor (`GTK_DEBUG=interactive cargo run`, aba "Visual" → mostrar fps), rolar com a roda por 10 s; repetir com `CESAR_ROUNDED_CLIP=1`. Registrar os dois fps médios. Se o squircle ficar mais de 10% abaixo, deixar `fallback_rounded` ligado por padrão **só na moldura** e anotar no arquivo.
- [ ] **Step 4: Commit**

```bash
git add docs/benchmarks && git commit -m "docs: plan 1 smoke test and memory baseline"
```

---

## Próximos planos (cada um com seu próprio documento)

| Plano | Entrega (seções da spec) |
|---|---|
| 2 · Busca e comandos | Busca estilo Spotlight `Ctrl+T/L` (§6.4) substituindo o diálogo temporário, comandos `Ctrl+K` (§6.5), criar/renomear pasta e arrastar abas |
| 3 · Histórico e perfis | Painel de histórico `Ctrl+Y` (§6.6), perfis com seletor e formulário (§6.7), janela anônima (§6.8) |
| 4 · Conteúdo | Bloqueio de anúncios, modo leitura, esconder elemento, CSS por site, vídeo flutuante, dividir tela (§6.9) |
| 5 · Desempenho e ciclo de vida | Abas que dormem, app "morno", segurar `Ctrl+Q`, arquivamento automático (§6.9) |
| 6 · Interações | Flyout das pastas com intenção + triângulo, tooltips aquecidos, animações de entrada/saída, barra de carregamento (§6.3, §6.11), atalhos editáveis (§6.10) |
| 7 · Importar do Brave | Favoritos e histórico (§6.9) |
| v1.x · MCP | §8 |
