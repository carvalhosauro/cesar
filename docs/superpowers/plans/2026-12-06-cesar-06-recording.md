# Gravação de demos pelo agente: plano de implementação

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** O agente grava a página que está usando em WebM (`record_start` / `record_stop`), com o cursor virtual no vídeo e o selo "Agente de IA" opcional.

**Architecture:** Um timer único (só durante a gravação) tira `WebView::snapshot` da aba gravada e entrega os quadros RGBA a um pipeline GStreamer (`appsrc ! videoconvert ! videoscale ! capsfilter ! vp9enc ! webmmux ! filesink`). O núcleo puro (estados, tamanho, nome do arquivo) fica em `src/record/` sem GTK nem GStreamer; o pipeline fica em `src/record/encoder.rs`; a cola com a janela fica em `src/ui/window/agent_ops/record.rs`. O visual do cursor e do selo vem do JS da página.

**Tech Stack:** Rust 2024, `gstreamer` e `gstreamer-app` (crates), GTK4/WebKitGTK 6 (já no projeto), `agent_page.js`.

**Spec:** `docs/superpowers/specs/2026-12-06-cesar-agent-recording-design.md`

## Global Constraints

- `unsafe_code = "forbid"`; `unwrap`/`expect`/`panic` fora de teste só com `#[expect(lint, reason = "...")]` (nunca `#[allow]`).
- Arquivo `.rs` até 600 linhas; função até 80 linhas e complexidade cognitiva 15.
- Camadas: GTK/WebKit só em `src/ui/`; GStreamer só em `src/record/encoder.rs` (a regra entra em `scripts/check-arch.sh` na Task 1); `rusqlite` só em `store.rs`.
- Commits em Conventional Commits, com os trailers de coautoria do projeto. Comentários e textos de interface em português; identificadores em inglês.
- Quadros: ~15 por segundo (timer de 66 ms), PTS pelo relógio real. Limite de **5 minutos** por gravação. **Uma** gravação por vez.
- Vídeo: pixels CSS (escala 1×), teto 1920×1080 mantendo a proporção, largura e altura pares. VP9 `deadline=realtime`.
- Arquivo: `<pasta Vídeos do usuário>/Cesar/cesar-AAAA-MM-DD-HHMMSS.webm`.
- `gst::init` só no primeiro `record_start`. Se o `perf-gate` falhar por causa da dependência: parar e reportar; orçamentos não sobem.
- Selo desligado (padrão): seta neutra (preta, contorno branco), sem etiqueta "Claude". Selo ligado: seta roxa com "Claude" e pílula "Agente de IA" no canto.
- Estados: `Idle`, `Recording`, `Ended(path)`. `record_stop` em `Idle` é erro. `record_start` em `Recording` é erro; em `Ended` descarta o caminho guardado e começa outra.
- Parar (botão da faixa) encerra a gravação, mas `record_stop` segue bloqueado até "Permitir de novo"; o usuário recebe uma notificação com o caminho quando a gravação termina sozinha.
- Mudanças de app passam pela skill `cesar-perf` antes de PR (`scripts/perf-gate`).

## Review Focus

1. A página navega durante a gravação: o cursor perde o estilo (o mundo JS é novo a cada carga) e voltaria roxo com "Claude" no vídeo sem selo. O esperado é seta neutra em todos os quadros.
2. Aba fechada ou Cesar fechado no meio da gravação: o arquivo precisa ficar um WebM válido (EOS enviado), não truncado.
3. Página lenta (o `snapshot` demora mais que 66 ms): não acumular quadros nem estourar memória; o vídeo mantém a velocidade real, com menos quadros.
4. Plugin GStreamer ausente, pasta de destino sem permissão ou disco cheio: `record_start`/`record_stop` respondem erro em português; o Cesar não cai.
5. A página muda de tamanho (redimensionar a janela, rotação): o vídeo mantém o tamanho inicial, com os quadros reescalados.

---

### Task 1: Dependência GStreamer e o codificador WebM

**Files:**
- Modify: `Cargo.toml`, `scripts/check-arch.sh`, `.github/workflows/ci.yml`, `.github/workflows/quality.yml`, `.github/workflows/deep-tests.yml`, `src/lib.rs`
- Create: `src/record/mod.rs` (só `pub mod encoder;` por enquanto), `src/record/encoder.rs`
- Test: `tests/record_encoder_test.rs`

**Interfaces:**
- Produces:
  - `pub struct Encoder` (privado por dentro)
  - `Encoder::start(path: &std::path::Path, width: u32, height: u32, fps: u32) -> Result<Encoder, String>` (inicializa o GStreamer na primeira chamada, cria o pipeline, vai a `Playing`)
  - `Encoder::push(&mut self, frame: &Frame<'_>) -> Result<(), String>`
  - `Encoder::finish(self) -> Result<(), String>` (EOS, espera o fim, vai a `Null`)
  - `pub struct Frame<'a> { pub width: u32, pub height: u32, pub rgba: &'a [u8], pub at: std::time::Duration }`

- [ ] **Step 1: Pré-requisito do sistema (o usuário roda).** O GStreamer de runtime já existe, mas faltam os pacotes `-dev` (`pkg-config gstreamer-1.0` falha). Peça ao usuário: `! sudo dnf install gstreamer1-devel gstreamer1-plugins-base-devel`. Confirme com `pkg-config --modversion gstreamer-1.0 gstreamer-app-1.0` (esperado: duas versões 1.26.x).
- [ ] **Step 2: Escrever o teste que falha** em `tests/record_encoder_test.rs`:
  - `encodes_synthetic_frames_to_a_valid_webm`: grava 30 quadros 320×180 RGBA sintéticos (cor muda a cada quadro, `at` = i × 66 ms) num `tempfile::TempDir`; depois de `finish()`, o arquivo existe, tem mais de 1 KB e começa com os bytes EBML `1A 45 DF A3`.
  - `frame_size_change_keeps_the_video_size`: 10 quadros 320×180, depois 10 quadros 400×200; `finish()` devolve `Ok` e o arquivo é WebM válido.
  - `unwritable_destination_is_an_error`: `Encoder::start` com `/proc/nope/x.webm` devolve `Err` com texto em português que menciona o arquivo.
  - `missing_encoder_element_is_an_error_not_a_panic`: `Encoder::start_with_encoder(path, w, h, fps, "vp9enc-que-nao-existe")` devolve `Err` que cita o plugin. A função é `pub` (teste de integração não enxerga `pub(crate)`), e `start` só chama `start_with_encoder(..., "vp9enc")`; acrescente essa assinatura à lista de Interfaces.
- [ ] **Step 3: Rodar e ver falhar:** `env -u RUSTUP_TOOLCHAIN cargo test --test record_encoder_test` → erro de compilação (módulo inexistente).
- [ ] **Step 4: Dependências e módulo.** `Cargo.toml`: `gstreamer` e `gstreamer-app` (última 0.24.x compatível; `cargo add` e fixe). Se o `cargo-deny` reclamar de licença (as crates são MIT/Apache), ajuste `deny.toml` só se necessário. `src/lib.rs`: `pub mod record;`. Implemente `Encoder` em `src/record/encoder.rs`: `gst::init` uma vez (`std::sync::Once` ou `OnceLock<Result>`); pipeline por `gst::parse::launch` com `appsrc name=src is-live=true format=time do-timestamp=false ! videoconvert ! videoscale ! capsfilter name=size ! <encoder> deadline=1 cpu-used=8 end-usage=cbr target-bitrate=2500000 ! webmmux ! filesink location=...` (ajuste as propriedades que o `vp9enc` aceitar); `appsrc` com `caps` `video/x-raw,format=RGBA,width,height,framerate=fps/1` e `max-bytes` pequeno (2 quadros) com `block=false` e `leaky-type=downstream` para nunca acumular; `capsfilter` fixa `width`×`height` do vídeo. `push` troca o caps do `appsrc` quando `frame.width/height` mudam. `finish` envia EOS, espera a mensagem `Eos`/`Error` no bus por no máximo 10 s e leva o pipeline a `Null`. Erros viram `String` em português ("Não foi possível criar o arquivo …", "Falta o plugin GStreamer `vp9enc`").
- [ ] **Step 5: Rodar e ver passar:** o mesmo comando, 4 testes ok.
- [ ] **Step 6: Guardrails.** `scripts/check-arch.sh`: nova regra "GStreamer só em `src/record/encoder.rs`" (padrão `\b(gst|gstreamer|gstreamer_app)::`); acrescente à regra de GUI o que for preciso para o arquivo novo não violar nada. CI (`ci.yml`, `quality.yml`, `deep-tests.yml`): acrescente `libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev` à lista do `apt-get install` e, no job que roda `tests/`, `gstreamer1.0-plugins-good gstreamer1.0-plugins-base` (o `vp9enc` está no `-good`). Rode `bash scripts/check-arch.sh`, `cargo clippy --all-targets -- -D warnings`, `cargo machete`.
- [ ] **Step 7: Commit:** `feat(record): WebM encoder on GStreamer`.

### Task 2: Núcleo puro: estados, tamanho, arquivo

**Files:**
- Create: `src/record/state.rs`, `src/record/size.rs`
- Modify: `src/record/mod.rs`
- Test: testes unitários dentro dos dois arquivos

**Interfaces:**
- Produces:
  - `pub const MAX_SECONDS: u64 = 300; pub const FPS: u32 = 15;`
  - `pub enum State { Idle, Recording { path: PathBuf, tab: u64 }, Ended(PathBuf) }`
  - `pub struct Recorder { state: State }` com `Recorder::new()`, `start(&mut self, path: PathBuf, tab: u64) -> Result<(), String>`, `finish(&mut self) -> Option<PathBuf>` (Recording → Ended; devolve o caminho; `None` se não gravava), `stop(&mut self) -> Result<PathBuf, String>` (Recording ou Ended → Idle com o caminho; Idle → erro "Nenhuma gravação em andamento"), `is_recording(&self) -> bool`, `recording_tab(&self) -> Option<u64>`.
  - `pub fn fit(width: u32, height: u32) -> (u32, u32)`: reduz para caber em 1920×1080 mantendo a proporção; largura e altura pares e ao menos 2.
  - `pub fn output_path(dir: &Path, stamp: &str) -> PathBuf` → `dir/cesar-<stamp>.webm`.

- [ ] **Step 1: Testes que falham** (nomes e asserções):
  - `start_while_recording_is_an_error` (`Err` com "já está gravando"), `start_after_ended_discards_the_old_path` (após `finish`, `start` ok e `stop` devolve o caminho novo), `stop_when_idle_is_an_error`, `stop_after_finish_returns_the_path_once` (segundo `stop` é erro), `finish_when_idle_is_none`.
  - `fit_keeps_small_pages` (`fit(1280, 720) == (1280, 720)`), `fit_makes_odd_sizes_even` (`fit(1281, 721) == (1280, 720)`), `fit_caps_4k_keeping_ratio` (`fit(3840, 2160) == (1920, 1080)`), `fit_caps_ultrawide` (`fit(3440, 1440)` tem largura ≤ 1920, altura ≤ 1080, ambas pares, e razão dentro de 1 %), `fit_never_returns_zero` (`fit(1, 1) == (2, 2)`).
  - `output_path_names_the_file` (`output_path(Path::new("/v/Cesar"), "2026-12-06-101530") == "/v/Cesar/cesar-2026-12-06-101530.webm"`).
- [ ] **Step 2: Rodar e ver falhar:** `cargo test --lib record::` → não compila.
- [ ] **Step 3: Implementar** as assinaturas acima; sem dependência de GTK nem GStreamer.
- [ ] **Step 4: Rodar e ver passar:** `cargo test --lib record::`.
- [ ] **Step 5: Commit:** `feat(record): recorder state machine and video size`.

### Task 3: Ferramentas MCP `record_start` e `record_stop`

**Files:**
- Modify: `src/agent/tools.rs` (variantes, catálogo, `parse_call`, testes), `docs/agent.md` fica para a Task 6

**Interfaces:**
- Consumes: nada das tasks anteriores.
- Produces: `Call::RecordStart { tab: Option<u64>, badge: bool }` e `Call::RecordStop`. Catálogo: `record_start` (schema: `badge` boolean, `tab`; descrição diz que o selo vem desligado e que o limite é 5 min) e `record_stop` (sem argumentos; devolve o caminho do `.webm`), logo depois de `screenshot` na ordem do catálogo.

- [ ] **Step 1: Testes que falham** em `tools.rs`: ajustar `catalog_has_all_tools` com os dois nomes novos depois de `"screenshot"`; `record_start_parses_badge_and_tab` (`{"badge": true, "tab": 3}` → `RecordStart { tab: Some(3), badge: true }`; `{}` → `RecordStart { tab: None, badge: false }`); `record_start_rejects_a_non_boolean_badge` (`{"badge": "sim"}` → `Err` que cita `badge`); `record_stop_takes_no_arguments` (`{}` → `RecordStop`).
- [ ] **Step 2: Rodar e ver falhar:** `cargo test --lib agent::tools`.
- [ ] **Step 3: Implementar** variantes, `ToolDef`s e o parse (use o helper `flag` quando ele já tratar não booleano; senão leia `Value::as_bool` e devolva `Err` quando o campo existir com outro tipo).
- [ ] **Step 4: Rodar e ver passar**, e `cargo clippy --all-targets -- -D warnings` (o `match` de `agent_dispatch` ainda não cobre as variantes novas: acrescente um braço provisório `Call::RecordStart { .. } | Call::RecordStop => done.send(Reply::Err("gravação ainda não implementada".into()))`, que a Task 5 substitui).
- [ ] **Step 5: Commit:** `feat(agent): record_start and record_stop tool definitions`.

### Task 4: Cursor e selo no JS da página

**Files:**
- Modify: `src/ui/agent_page.js` (cursor virtual, linhas ~40-100 e o `return {…}` do fim)

**Interfaces:**
- Produces: `__cesar.cursorStyle(badge: boolean | null)`: `null` restaura o estilo normal (seta roxa com a etiqueta "Claude", sem pílula); `false` = seta neutra (preta, contorno branco), anel neutro, sem etiqueta e sem pílula; `true` = seta roxa com a etiqueta "Claude" mais a pílula "Agente de IA" fixa no canto inferior direito do viewport, dentro do mesmo shadow root. Devolve `{ ok: true }`. Cria o cursor se ainda não existir. Idempotente.

- [ ] **Step 1: Teste que falha** (`tests/` de JS não existe; o teste é no smoke): em `scripts/agent-smoke.py`, antes da Task 6 completar, acrescente `check("cursorStyle(false) leaves no Claude tag", ...)`: `run_js` com `document.getElementById("cesar-agent-cursor").shadowRoot.querySelector(".tag")` depois de `__cesar.cursorStyle(false)` — o `run_js` roda no mundo da página, não no mundo `cesar-agent`; então o teste usa `click` num elemento da fixture e inspeciona `shadowRoot` via `run_js` (o `host.shadowRoot` é `open`): esperado, depois de uma gravação com `badge=false`, que `.tag` esteja `display:none` ou ausente e que `.pill` não exista; com `badge=true`, `.tag` visível e `.pill` com texto "Agente de IA". (Este passo só escreve os checks; eles rodam na Task 6.)
- [ ] **Step 2: Implementar** `cursorStyle` e a pílula. O estilo vive em classes do shadow root (`.neutral`, `.badge`), alternadas por `cursorStyle`; `cursorHost()` não muda de comportamento quando ninguém chamou `cursorStyle`. Exporte no objeto retornado.
- [ ] **Step 3: Verificar a sintaxe:** `node --check src/ui/agent_page.js` (se `node` existir; senão, `cargo build` embute o arquivo e o smoke da Task 6 o exercita).
- [ ] **Step 4: Commit:** `feat(agent): neutral virtual cursor and optional AI badge for recordings`.

### Task 5: Integração na janela do agente

**Files:**
- Create: `src/ui/window/agent_ops/record.rs`
- Modify: `src/ui/window/agent_ops.rs` (mod, dispatch, `Screenshot`), `src/ui/window/agent_ops/page.rs` (prefixo de estilo em `point_then`/`page_call` da ação), `src/ui/window.rs` (campo `recorder` em `Inner`, encerramento ao fechar aba/janela)
- Test: unitários onde houver lógica pura; o resto no smoke (Task 6)

**Interfaces:**
- Consumes: `crate::record::{Recorder, fit, output_path, FPS, MAX_SECONDS}`, `crate::record::encoder::{Encoder, Frame}`, `Call::{RecordStart, RecordStop}`, `__cesar.cursorStyle`.
- Produces: `record::start(inner: &Shared, tab: Option<u64>, badge: bool, done: Done)`, `record::stop(inner: &Shared, done: Done)`, `record::finish_if_recording(inner: &Shared, reason: &str)` (usado ao Parar, fechar aba e fechar janela), `record::cursor_style_js(inner: &Shared) -> Option<String>` (a expressão `__cesar.cursorStyle(<badge>)` enquanto grava).

- [ ] **Step 1: `record_start`.** Resolve a aba (`agent_tab`) e a view (`agent_view`). Tamanho: `fit(view.width(), view.height())` em pixels CSS. Pasta: `glib::user_special_dir(glib::UserDirectory::Videos)` (se `None`, `~/Videos`) + `Cesar/`, criada com `create_dir_all`; nome com `glib::DateTime::now_local()` formatado `%Y-%m-%d-%H%M%S`. Chama `Recorder::start`, `Encoder::start`, aplica `cursorStyle(badge)` na página, registra `agent_bar.connect_stop` para `finish_if_recording`, arma o timer de 66 ms e o corte de 300 s. Responde "Gravando em <caminho>" . Qualquer erro devolve `Reply::Err` e deixa o `Recorder` em `Idle`.
- [ ] **Step 2: Timer de captura.** `glib::timeout_add_local(66 ms)`: se o snapshot anterior ainda não voltou, pula o tick (contador de quadros pulados em `crate::perf`, só leitura em `perf_stats`). Senão, `view.snapshot(Visible, …)`; no retorno baixa a textura como RGBA (`gdk::TextureDownloader` com `MemoryFormat::R8g8b8a8`), monta `Frame { at: início.elapsed() }` e chama `Encoder::push`; erro de `push` encerra a gravação (`finish_if_recording`) e guarda a mensagem para o `record_stop`. O timer devolve `ControlFlow::Break` quando o `Recorder` deixa de gravar.
- [ ] **Step 3: `record_stop` e `finish_if_recording`.** `finish_if_recording` faz `Recorder::finish`, `Encoder::finish` (que fecha o arquivo), restaura `cursorStyle(null)` se a aba ainda existe e, quando a causa não foi um `record_stop`, mostra notificação do sistema "Gravação salva em <caminho>" (mesmo mecanismo das permissões do agente). `record_stop` chama `finish_if_recording` se ainda gravava, depois `Recorder::stop` e responde o caminho; se o `Encoder::finish` falhou, responde o erro. Ligue `finish_if_recording` ao fechamento da aba gravada e da janela do agente (onde `Done` já trata a janela fechada) e à saída do app.
- [ ] **Step 4: Cursor durante a gravação.** Em `page.rs`, as chamadas que movem o cursor (`point_then`) passam a rodar `cursor_style_js` antes do `__cesar.point(...)` (o mundo JS é novo a cada carga, então o estilo precisa ser reaplicado). `Call::Screenshot` deixa de esconder o cursor quando `Recorder::is_recording()`.
- [ ] **Step 5: Substituir o braço provisório da Task 3** em `agent_dispatch` por `Call::RecordStart { tab, badge } => record::start(...)` e `Call::RecordStop => record::stop(...)`.
- [ ] **Step 6: Testes unitários da lógica pura** que surgir (por exemplo, `fn due_frames(elapsed_ms, last_ms) -> bool`), em `record.rs`. Verifique `cargo build`, `cargo clippy --all-targets -- -D warnings`, `bash scripts/check-size.sh`, `bash scripts/check-arch.sh`.
- [ ] **Step 7: Commit:** `feat(agent): record the agent's page to WebM`.

### Task 6: Testes de ponta a ponta, medição e documentação

**Files:**
- Modify: `scripts/agent-smoke.py`, `scripts/bench.py` e `scripts/bench_lib.py` (cenário `record`), `docs/perf/budgets.json`, `docs/agent.md`, `docs/performance.md`, `README.md`

- [ ] **Step 1: Smoke** (`python3 scripts/agent-smoke.py`), com as fixtures `form.html`: `record_stop` sem gravação → erro; `record_start` → `tab_open` na fixture → `click` num botão → navegar para `console.html` (cobre a Review Focus 1: o `shadowRoot` do cursor na nova página sem `.tag` e sem `.pill` quando `badge=false`) → `record_stop` devolve um caminho; o arquivo existe, > 1 KB, começa com `1A 45 DF A3`; `record_start` duas vezes seguidas → segundo é erro; `record_start {badge: true}` → depois de um `click`, o `.pill` existe com "Agente de IA"; fechar a aba durante a gravação (`tab_close`) e então `record_stop` ainda devolve um arquivo WebM válido (Review Focus 2). Aponte a pasta Vídeos para a pasta temporária do smoke para não sujar `~/Videos` (um `user-dirs.dirs` próprio via `XDG_CONFIG_HOME`: o GLib ignora a variável `XDG_VIDEOS_DIR` sozinha).
- [ ] **Step 2: Medição.** Novo cenário `record` no `bench.py`: grava 20 s numa fixture leve com cliques repetidos e reporta `record.cpu_pct` (árvore), `record.ui_cpu_pct`, `record.pss_mb`, `record.frames_skipped` e, depois do `record_stop`, `idle_after.cpu_pct` e `idle_after.wakeups_s`. Orçamentos novos em `budgets.json` com folga sobre a primeira medição (documente a medição no `docs/performance.md`, não o chute). Critério fixo: `idle_after` igual ao `idle1` (≤ 0,5 % de CPU).
- [ ] **Step 3: Página lenta e mudança de tamanho** (Review Focus 3 e 5): no smoke ou no `bench.py record`, uma página que faz trabalho pesado em JS (laço de 200 ms) durante a gravação: `frames_skipped > 0`, memória do Cesar não cresce mais de 50 MB e o arquivo é válido. Redimensionar o viewport da página gravada (`run_js` com `window.resizeTo` não vale em aba; use um `iframe` de largura variável na fixture) e confirmar WebM válido.
- [ ] **Step 4: Docs.** `docs/agent.md`: linhas de `record_start`/`record_stop` na tabela de ferramentas, uma seção "Gravação" (destino, limite de 5 min, selo, estados, Parar e a notificação, o que o cursor mostra) e a correção da frase "Ele fica fora dos screenshots do agente" (agora só fora dele quando não grava). `README.md`: uma linha. `docs/performance.md`: cenário `record` na tabela de cenários e o resultado medido. `docs/guardrails.md`: a regra de GStreamer da Task 1.
- [ ] **Step 5: Portão final.** `env -u RUSTUP_TOOLCHAIN cargo test`, `cargo clippy --all-targets -- -D warnings`, `python3 scripts/agent-smoke.py`, depois a skill `cesar-perf` (`python3 scripts/perf-gate`) e cole a tabela na seção "Performance" do PR. Se `startup.first_frame_ms` ou `mem1.pss_mb` regredirem por causa do link com GStreamer, pare e reporte (não suba orçamento).
- [ ] **Step 6: Commit:** `test(record): smoke, benchmark scenario and docs`; depois push e atualização do PR.
