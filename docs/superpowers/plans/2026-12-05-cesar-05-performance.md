# Cesar — Plano 5: Performance e uso de recursos Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** O Cesar vira um navegador leve com números para provar. Atacar o que as medições de 2026-12-05 mostraram, em ordem de ganho. Deixar uma rotina (benchmark versionado, skill do projeto e portão por PR) que obriga toda feature a medir e não piorar.

**Architecture:**
- **Medir primeiro:** contadores leves no app (`src/perf.rs`, desligados por padrão, expostos pela ferramenta MCP `perf_stats`) e `scripts/bench.py`. O `bench.py` vem do harness usado nas medições: dirige um build de release pelo MCP e lê `/proc`.
- **Depois corrigir**, na ordem dos números:
  1. recorte squircle da página rasterizado na CPU a cada quadro;
  2. disco na thread da interface;
  3. pico de abas acordadas;
  4. lateral recriada inteira;
  5. abertura e timers;
  6. memória do WebKit;
  7. animações.
- Cada correção registra o antes e o depois em `docs/performance.md`.

**Tech Stack:** Rust, gtk4-rs 0.11, webkit6 0.6, rusqlite, gio (`MemoryMonitor`), Python 3 (scripts), `perf` (com `kernel.perf_event_paranoid=1`). Branch `plan-05-performance`, rebaseado sobre a `main` com os guardrails.

**Spec:** `docs/superpowers/specs/2026-12-04-cesar-v1-design.md` §9 critério 3 ("memória total bem abaixo do Brave") e §10 ("política exata de sono das abas").

**Medições de partida:** `~/repo/me/cesar-perf/2026-12-05-medicoes.md`, com scripts e dados brutos em `~/repo/me/cesar-perf/2026-12-05-dados/`.

## O que as medições mostraram (base deste plano)

| Achado | Número | Task |
|---|---|---|
| Vídeo 480p visível | 84–97 % de um núcleo; interface 42–47 % | 3 |
| Pilhas da interface durante o vídeo (`perf -g`) | **27 %** em `gsk_gpu_upload_cairo_op`: o `push_fill` do squircle é rasterizado pelo cairo na CPU e enviado à GPU a cada quadro. **14 %** é o kernel alocando o buffer de upload novo (shmem); **10 %** é o submit Vulkan. | 3 |
| Decodificação do vídeo | Já é por hardware (`iHD_drv_video.so` no perfil, sem libvpx/dav1d). Hipótese descartada; o custo do WebKit é o compositor e o JS da página. | — |
| `Store::save` e `add_visit` na thread da interface (btrfs) | 10–12 ms cada, pior caso 68 ms; WAL leva a 3,4 ms | 4 |
| Abrir 20 abas | pico de 2136 MB; 1333 MB aos 90 s com 6 processos de página (limite: 4 acordadas) | 5 |
| Carregamento: CPU da interface | fontconfig em 24 % (lateral recriada a cada redesenho) | 6 |
| Interface sem abas | 111 MB de PSS (bibliotecas, não o nosso código) | 8 (metas) |
| Página trivial | 120 MB por processo; lista compilada de 47 MB mapeada em cada um | 8 |
| Parado | 0,02 % sem abas, 0,57 % com 20 abas | manter |

## Global Constraints

- **Máquina de referência:** Fedora 43, KDE Wayland, Intel Iris Xe, 8 núcleos, 7,5 GB, btrfs. Medidas em build `--profile profiling` (release + `debug = "line-tables-only"`, sem strip), salvo o tamanho do binário, medido em `release`.
- **Guardrails da `main` valem para todo commit:**
  - arquivo `.rs` com no máximo 600 linhas, e os arquivos de `scripts/size-baseline.txt` só diminuem;
  - função com no máximo 80 linhas e complexidade 15;
  - `#[expect(.., reason)]`, nunca `#[allow]`;
  - camadas: GTK e WebKit só na UI, `rusqlite` só em `store.rs`;
  - Conventional Commits;
  - cobertura do núcleo ≥ 93 %.
- **Orçamentos revisados** (`docs/perf/budgets.json`; o `bench.py --check` falha quando algum estoura):

  | Métrica | Orçamento | Partida |
  |---|---|---|
  | Abertura até o primeiro quadro (cache quente) | ≤ 450 ms | não medido |
  | CPU parada, 1 aba, árvore inteira, 60 s | ≤ 0,5 % | 0,02 % |
  | CPU parada, 20 abas | ≤ 1 % | 0,57 % |
  | Vídeo 480p visível: processo da interface | ≤ 10 % | 42–47 % |
  | Vídeo 480p visível: árvore inteira | ≤ 60 % | 84–97 % |
  | PSS da interface sem abas | ≤ 120 MB | 111 MB |
  | PSS total com 1 aba (`example.com`) | ≤ 250 MB | 267 MB |
  | Pico ao abrir 20 abas | ≤ 1200 MB | 2136 MB |
  | 20 abas após 90 s | ≤ 900 MB | 1333 MB |
  | 20 abas após 5 min | ≤ 650 MB | 766 MB |
  | `Store::save` com 50 abas (disco real) | p95 ≤ 2 ms | 14 ms |
  | Gravações no banco ao abrir 20 abas | ≤ 15 | 76 |
  | Sessão sem mudança | 0 gravações | — |
  | Redesenho da lateral com 50 abas | p95 ≤ 2 ms | não medido |
  | Animações (dobrar a lateral, paleta) | 0 quadros > 25 ms | não medido |
- Contadores de performance custam zero quando desligados: um `Cell<bool>` checado antes de medir, sem alocação.
- Nenhuma otimização entra sem o número de antes e o de depois.
- **Toda execução do benchmark vai para o histórico**, em `docs/perf/history/<data>-<commit7>-<rótulo>.json`. O formato é estável e versionado (`"schema": 1`); `bench.py compare A B` mostra a diferença.
- **Dois níveis de medida:**
  - *headless*: microbenchmarks em `cargo test --profile profiling --test perf_micro`, que rodam no CI;
  - *GUI*: `bench.py`, na máquina de referência, antes de cada merge.
- `perf` sempre com `DEBUGINFOD_URLS=` (sem rede), para o relatório não travar baixando símbolos.

## Review Focus

1. **Recorte novo deixa vazar conteúdo pelos cantos** (a página aparece fora da curva) ou deixa uma faixa de cor errada no tema escuro, ou com a cor de acento. O teste é a geometria dos cantos (`corner_patches_cover_the_curve`) e a captura de tela comparada nos dois temas (Task 3).
2. **Salvamento pulado ou visita na fila perdidos ao fechar o app.** Fechar logo depois de uma mudança mantém a mudança; visitas na fila são gravadas no `teardown` (Task 4: `any_change_is_written`, `queued_visits_survive_close`).
3. **Pressão de memória adormece a aba que você está usando, a que toca áudio ou a do agente**: nunca (Task 5: `pressure_never_sleeps_active_or_audio`).
4. **Lateral atualizada parcialmente fica errada**: o título, o favicon, o ativo ou a marca do agente na aba errada depois de mover, fixar ou fechar. Mudança estrutural sempre reconstrói tudo (Task 6: `diff_detects_structural_changes`, `diff_lists_only_changed_rows`).
5. **Benchmark instável dá falso alarme** (variação maior que 15 % entre execuções iguais). Mediana de 3 execuções, e o orçamento tem folga; páginas reais ficam fora do portão rápido (Task 2: `--quick` só com fixtures locais).

---

### Task 1: Abrir espaço no `window.rs`

O ratchet trava o `window.rs` em 2693 linhas, e as Tasks 3–7 precisam mexer nele. A seção do agente (de `// ---- Agent (MCP)` até o fim, cerca de 700 linhas) muda para `src/ui/agent_ops.rs`, sem mudar o comportamento.

**Files:** Create `src/ui/agent_ops.rs`; Modify `src/ui/window.rs`, `src/ui/mod.rs`, `src/ui/agent_server.rs`, `scripts/size-baseline.txt`

**Interfaces:**
- `agent_ops.rs`: `pub(crate) fn agent_dispatch(app, call, reply)` (mesma assinatura) e `pub(super) fn watch_agent_questions`. Os helpers do agente vão junto.
- `window.rs`: o que o agente usa (`Shared`, `Inner`, `render_sidebar`, `drop_view`, `active_view`, …) passa a `pub(super)`.
- [ ] **Step 1:** Mover o código. `cargo build`, `cargo clippy --all-targets -- -D warnings` e `cargo test` passam.
- [ ] **Step 2:** `python3 scripts/agent-smoke.py`: 22/22 com o build novo.
- [ ] **Step 3:** Baixar a linha do `window.rs` em `size-baseline.txt` para o tamanho novo; `scripts/check-size.sh` sai 0. Commit `refactor(ui): move agent operations out of window.rs`.

### Task 2: Medir — contadores, benchmark e perfil

**Files:** Create `src/perf.rs`, `scripts/bench.py`, `scripts/bench_lib.py`, `scripts/profile.sh`, `docs/perf/budgets.json`, `docs/performance.md`, `scripts/fixtures/{video.html,ad.html}`; Modify `src/lib.rs`, `src/agent/tools.rs`, `src/ui/agent_ops.rs`, `src/main.rs`, `Cargo.toml`

**Interfaces — Produces:**
- `perf.rs` (puro, sem GTK):
  - `Histogram` (µs, anel de 4096): `record(us)`, `summary() -> Summary { count, p50, p95, max }`;
  - `FrameStats`: `record_interval(us)`, `dropped(threshold_us) -> u64`, `worst_us()`;
  - `Counters { renders_full, renders_rows, render_us: Histogram, saves, save_skips, save_us: Histogram, visits_flushed, frames: FrameStats }`;
  - `thread_local! COUNTERS`, `pub fn enabled() -> bool`, `pub fn set_enabled(bool)`, `pub fn time<T>(h: fn(&mut Counters) -> &mut Histogram, f: impl FnOnce() -> T) -> T`. Com `enabled()` falso, `time` só chama `f`.
  - `CESAR_PERF=1` liga desde a abertura.
- Ferramenta MCP `perf_stats {reset?: bool}`: liga os contadores e devolve JSON com os contadores, `startup_ms` (primeiro `after-paint` da primeira janela) e `pid`. Passa a ser a 15ª do catálogo.
- `Cargo.toml`:
  - `[profile.release]` com `lto = "thin"`, `codegen-units = 1`, `strip = true`;
  - `[profile.profiling]` com `inherits = "release"`, `debug = "line-tables-only"`, `strip = false`.
- `bench_lib.py`: o harness das medições (`start`, `stop`, `tree`, `pss_kb`, `sample`, `call`), com XDG próprio em `~/.cache/cesar-bench/run`.
- `bench.py`:
  - cenários:
    - `startup` (5 execuções, `startup_ms` e socket);
    - `idle0`;
    - `idle1` (fixture local);
    - `mem1` (fixture local);
    - `video` (fixture local `video.html` com um VP9 gerado pelo `gst-launch-1.0` em `~/.cache/cesar-bench`, janela visível pelo KWin; pula com aviso se a janela não ficar visível);
    - `twenty` (20 sites reais: pico, 90 s, 5 min, gravações no banco);
    - `render` (50 abas → `perf_stats`);
    - `animate`;
  - opções `--repeat N` (mediana e dispersão), `--label`, `--check`, `--quick` (`startup`, `idle1`, `mem1`, `render`; só fixtures, cerca de 2 min) e `compare A B`;
  - grava o JSON no histórico.
- `profile.sh <cenário> [segundos]`: `perf record -F 499 -g` no PID do Cesar e nos processos de página durante o cenário. Gera `perf report` resumido (DSO, top 25 símbolos com e sem filhos) em `docs/perf/profiles/<data>-<cenário>.txt`.
- [ ] **Step 1: Testes** — `histogram_percentiles` (1..100 → p50 = 50, p95 = 95, max = 100), `histogram_ring_keeps_recent`, `frame_stats_counts_dropped` (16, 17, 40, 16 com limite de 25 → 1), `time_is_passthrough_when_disabled`, `catalog_has_all_tools` com 15 ferramentas e `perf_stats` presente.
- [ ] **Step 2–4:** FAIL → implementar → `cargo test` PASS.
- [ ] **Step 5:** `bench.py --repeat 3 --label baseline` e `profile.sh video 15`. Registrar a linha de base em `docs/performance.md`, junto com os achados das medições de 2026-12-05.
- [ ] **Step 6:** Commit `perf: in-app counters, perf_stats tool, benchmark and profiling scripts`.

### Task 3: Recorte da página sem rasterizar na CPU

**Files:** Modify `src/ui/squircle.rs`, `src/ui/squircle_bin.rs`; Test: `squircle.rs` tests

**Interfaces — Produces:**
- `pub fn corner_extent(w, h, radius, smoothing) -> f64`: o lado do quadrado de cada canto onde a curva fica (o `p` do `corner_params`, limitado pelo orçamento).
- `SquircleBin::snapshot` com filho que preenche o widget (o quadro da página):
  1. tira o snapshot do filho uma vez num nó (`gtk::Snapshot::new` → `to_node`);
  2. desenha o nó com `push_clip` no retângulo central, que não toca os cantos (cruz de dois retângulos);
  3. desenha os 4 quadrados dos cantos (`corner_extent × corner_extent`) com `push_fill` do squircle, reaproveitando o mesmo nó.

  A máscara rasterizada fica limitada a 4 quadrados pequenos, em vez da janela inteira.
- Bordas e fundos pequenos (linhas da lateral, botões) continuam no caminho atual, que tem custo baixo.
- [ ] **Step 1: Testes** — `corner_extent_matches_corner_params` (r = 6, s = 0,6 → 9,6; em caixa estreita, limitado a metade do menor lado) e `corner_patches_cover_the_curve` (todo ponto do contorno do `squircle()` fica dentro de algum quadrado de canto ou sobre a borda reta).
- [ ] **Step 2–4:** FAIL → implementar → PASS.
- [ ] **Step 5:**
  - `bench.py video --repeat 3` antes e depois: interface ≤ 10 % e árvore ≤ 60 %;
  - `profile.sh video`: `gsk_gpu_upload_cairo_op` abaixo de 2 %;
  - captura de tela dos cantos nos temas claro e escuro, sem vazamento (Review Focus 1).
- [ ] **Step 6:** Se a interface continuar acima de 10 %, perfilar de novo, registrar o próximo consumidor e corrigir na mesma Task, ou ledger com Ruling.
- [ ] **Step 7:** Commit `perf(ui): clip the page squircle only at the corners`.

### Task 4: Banco fora do caminho dos quadros

**Files:** Modify `src/store.rs`, `src/ui/window.rs`; Test `tests/store_test.rs`

**Interfaces — Produces:**
- `Store::open` liga `journal_mode=WAL` e `synchronous=NORMAL`.
- `Store` guarda o hash (`u64`, `DefaultHasher` sobre tudo o que `save` grava) da última sessão gravada ou carregada. `pub fn save(&mut self, s: &Sidebar) -> Result<bool, StoreError>` devolve `false` sem tocar no disco quando o hash não mudou.
- `pub fn add_visits(&mut self, visits: &[(String, String, i64)]) -> Result<(), StoreError>`: uma transação, com a mesma regra de colapso de 30 min do `add_visit`, que passa a chamá-la.
- `window.rs`:
  - `record_visit` põe a visita numa fila (`Inner::visit_queue`), gravada a cada `VISIT_FLUSH_MS = 2000` por um timer único que só existe enquanto a fila tem itens;
  - o `teardown` grava a fila e salva a sessão;
  - `save_now` conta `saves` e `save_skips` nos contadores.
- [ ] **Step 1: Testes**:
  - `wal_mode_is_on`;
  - `unchanged_session_is_not_written` (segunda `save` igual → `false`, e `PRAGMA data_version` não muda);
  - `loaded_session_saved_unchanged_is_skipped`;
  - `any_change_is_written` (título → `true`, e `load` devolve o novo);
  - `add_visits_collapses_like_add_visit`;
  - `queued_visits_survive_close` (fila gravada pelo caminho do `teardown`, que vira uma função pura `flush_visits(store, queue)`).
- [ ] **Step 2–4:** FAIL → implementar → PASS.
- [ ] **Step 5:**
  - microbenchmark no disco real (`TMPDIR=~/.cache/cesar-bench/tmp`): `save` de 50 abas com p95 ≤ 2 ms;
  - `bench.py twenty`: 15 gravações ou menos ao abrir 20 abas.
- [ ] **Step 6:** Commit `perf(store): WAL, skip unchanged saves and batch history writes`.

### Task 5: Sono das abas na hora certa

**Files:** Modify `src/sleep.rs`, `src/ui/window.rs`, `src/webkit_factory.rs`

**Interfaces — Produces:**
- `pub enum Pressure { None, Low, Critical }`.
- `pub fn policy_for(total_ram_mb: u64, pressure: Pressure) -> SleepPolicy`:
  - até 8 GB, sem pressão: 4 abas, ocioso 5 min;
  - acima de 8 GB: 6 abas, 10 min;
  - `Low`: 2 abas, 1 min;
  - `Critical`: `max_awake` 0 e ocioso 0 (sobram só as protegidas).
- `pub fn total_ram_mb(meminfo: &str) -> Option<u64>`, que lê o texto de `/proc/meminfo`.
- `window.rs`:
  - a checagem de sono roda também logo depois de abrir uma aba em segundo plano e no `load-changed` `Finished`, não só a cada 30 s;
  - `gio::MemoryMonitor::dup_default()`: o sinal `low-memory-warning` vira `Pressure` e uma checagem imediata;
  - a aba do agente e a ativa nunca dormem.
- **Os 6 processos:** investigar com `bench.py twenty` e `ps` por janela. Hipóteses:
  - um `WebContext` por janela (normal + agente);
  - processo pré-aquecido;
  - `related_view`.

  Corrigir se for nosso (por exemplo, um `WebContext` compartilhado por perfil); senão, ledger com Ruling.
- [ ] **Step 1: Testes** — `policy_scales_with_ram`, `pressure_tightens_policy`, `pressure_never_sleeps_active_or_audio`, `total_ram_reads_meminfo`.
- [ ] **Step 2–4:** FAIL → implementar → PASS.
- [ ] **Step 5:** `bench.py twenty --repeat 2` antes e depois: pico ≤ 1200 MB, 90 s ≤ 900 MB, 5 min ≤ 650 MB.
- [ ] **Step 6:** Commit `perf: sleep tabs on open and on memory pressure`.

### Task 6: Lateral incremental

**Files:** Create `src/model/render_diff.rs`; Modify `src/model/mod.rs`, `src/ui/sidebar_view.rs`, `src/ui/window.rs`

**Interfaces — Produces:**
- `pub struct RowState { title, site, active, icon_key: Option<u64>, working, loading }` (`PartialEq`).
- `pub struct Snapshot { structure: Vec<StructItem>, rows: HashMap<TabId, RowState>, folded: bool }`, com a ordem de pins, pastas (aberta ou fechada), soltas e o modo dobrado.
- `pub enum RenderPlan { Nothing, Rows(Vec<TabId>), Rebuild }`.
- `pub fn plan(prev: Option<&Snapshot>, next: &Snapshot) -> RenderPlan`.
- `SidebarView::update_rows(&self, rows: &[(TabId, &RowState)], icons)`: troca só o conteúdo das linhas guardadas por `TabId` no último `render`.
- `render_sidebar` monta o `Snapshot`, decide pelo `plan` e conta `renders_full` ou `renders_rows`.
- [ ] **Step 1: Testes** — `diff_detects_structural_changes` (mover, fixar, fechar, abrir pasta, dobrar → `Rebuild`), `diff_lists_only_changed_rows` (título de uma aba → `Rows([id])`; ativo trocado → as duas), `same_snapshot_is_nothing`.
- [ ] **Step 2–4:** FAIL → implementar → PASS.
- [ ] **Step 5:**
  - `bench.py render`: p95 ≤ 2 ms com 50 abas;
  - `profile.sh load`: fontconfig abaixo de 5 % da CPU da interface.
- [ ] **Step 6:** Commit `perf(ui): update only the sidebar rows that changed`.

### Task 7: Abertura e trabalho ocioso

**Files:** Modify `src/ui/window.rs`, `src/main.rs`, `src/adblock/blocker.rs`; Update `docs/performance.md`

- `startup_ms` (Task 2) mede a abertura até o primeiro quadro.
- Depois do primeiro quadro, num idle de prioridade baixa:
  - a leitura e checagem das listas do bloqueador (o filtro já compilado continua carregando antes da primeira página);
  - o pedido de favicons das abas que não estão visíveis.
- Auditoria das fontes periódicas (`timeout_add*`) e das animações CSS infinitas: cada uma ganha dono e motivo numa tabela em `docs/performance.md`. As que rodam sem necessidade com a janela escondida param.
- A checagem de sono a cada 30 s só fica armada enquanto houver mais abas acordadas que o `max_awake`, ou abas com tempo para dormir.
- [ ] **Step 1:** Implementar; `cargo test` PASS.
- [ ] **Step 2:** `bench.py startup idle0 idle1 --repeat 3`: primeiro quadro ≤ 450 ms e parado ≤ 0,5 %. A fixture `ad.html` continua bloqueada na primeira carga.
- [ ] **Step 3:** Commit `perf: defer startup work and drop idle timers`.

### Task 8: Memória do WebKit

**Files:** Modify `src/webkit_factory.rs`, `src/adblock/*`; Update `docs/performance.md`

- **Lista compilada (47 MB):**
  - medir o PSS de um processo de página com a lista e sem ela (`bench.py mem1`, perfil sem bloqueio);
  - testar a EasyList sozinha contra EasyList + EasyPrivacy, e contra a remoção das regras genéricas raras;
  - critério: a fixture `ad.html` e 5 sites reais continuam bloqueando os anúncios visíveis;
  - registrar o tamanho, o PSS e a escolha.
- **Limites de memória:** 1536/512 MB contra 1024/384 MB no `twenty`, sem quebrar o YouTube em tela cheia (verificação manual, anotada).
- **Favicons:** texturas de no máximo 32 px; as de abas fechadas são liberadas.
- [ ] **Step 1–2:** Implementar o que os números indicarem; `cargo test` PASS.
- [ ] **Step 3:** `bench.py mem1 twenty`: PSS total com 1 aba ≤ 250 MB.
- [ ] **Step 4:** Commit `perf: smaller content-blocker footprint and calibrated WebKit limits`.

### Task 9: Fluidez das animações

**Files:** Modify `src/agent/tools.rs`, `src/ui/agent_ops.rs`, `src/ui/width_clip.rs`, `src/ui/sidebar_view.rs`, `src/ui/palette.rs` (conforme os números)

- Ferramenta MCP `perf_animate {what: "fold" | "palette"}`: roda a animação na janela do agente medindo os intervalos do frame clock (`after-paint`). Responde `{frames, dropped, worst_ms}`. Passa a ser a 16ª ferramenta.
- `bench.py animate`, com 5 execuções de cada.
- Se perder quadros: o `WidthClip` muda `width_request` a cada quadro, o que força a medida e a alocação da lateral inteira. Trocar por transformação no snapshot e aplicar a largura final só no fim.
- [ ] **Step 1: Teste** — `catalog_has_all_tools` com 16 ferramentas. **Step 2:** Medir. **Step 3:** Corrigir até zero quadros perdidos a 60 Hz. **Step 4:** Commit `perf(ui): animations without dropped frames`.

### Task 10: Microbenchmarks headless no CI

**Files:** Create `tests/perf_micro.rs`; Modify `.github/workflows/ci.yml`

- `tests/perf_micro.rs`, com `#[ignore]` (rodados com `--ignored`), cada um com orçamento. Mediana de 20 rodadas; falha se passar do orçamento × 1,5.
  - `render_plan_500_tabs`: ≤ 0,2 ms;
  - `store_save_unchanged`: ≤ 0,05 ms;
  - `store_save_50_tabs`: ≤ 3 ms, em arquivo em disco, `TMPDIR` do runner;
  - `search_rank_1000`: ≤ 2 ms;
  - `adblock_convert_full`: ≤ 0,5 s, usando a lista em `~/.cache` se existir, senão pulado com aviso.
- `ci.yml`: job `perf-micro` com `cargo test --profile profiling --test perf_micro -- --ignored`.
- [ ] **Step 1:** Os microbenchmarks passam localmente. **Step 2:** Workflow verde no push do branch (`gh run watch`). **Step 3:** Commit `ci: headless performance budgets`.

### Task 11: Skill `cesar-perf` e portão por PR

**Files:** Create `.claude/skills/cesar-perf/SKILL.md`, `.claude/skills/cesar-perf/reference.md`, `.github/pull_request_template.md`, `scripts/perf-gate`; Modify `CLAUDE.md` do projeto (criar se não houver), `docs/guardrails.md`

- Escrita com `superpowers:writing-skills` (testada com um subagente antes de valer).
- `SKILL.md`: vale para toda feature ou PR que toca o app.
  1. Antes de codar, ler os orçamentos e os pontos quentes conhecidos.
  2. Ao terminar, rodar `scripts/perf-gate` (microbenchmarks + `bench.py --quick --check`, comparando com a última execução da `main` no histórico).
  3. Se alguma métrica piorou mais de 5 %, ou estourou o orçamento: `scripts/profile.sh`, causa explicada no PR e correção, ou justificativa com aprovação explícita.
  4. Colar a tabela do `compare` no PR.
- `reference.md`, o conhecimento acumulado:
  - como cada métrica é medida;
  - receitas (`perf -g` com `DEBUGINFOD_URLS=`, `perf_stats`, `perf_animate`, Web Inspector, inspetor do GTK);
  - armadilhas já encontradas:
    - `push_fill` grande rasterizado na CPU a cada quadro;
    - `fsync` na thread da interface;
    - lateral recriada inteira;
    - abas acordadas até o timer;
    - views escondidas sem tamanho;
    - fontes periódicas sem dono;
    - debuginfod travando o `perf report`;
  - a tabela de decisões com os números.
- `scripts/perf-gate`: roda tudo, imprime a tabela, sai ≠ 0 em regressão e salva no histórico com o rótulo da branch.
- Template de PR com a seção "Performance": tabela do `compare` e checkbox "perf-gate passou".
- `CLAUDE.md` do projeto: "Toda mudança no app passa pela skill `cesar-perf` antes do merge."
- [ ] **Step 1:** Escrever a skill, com o cenário de teste: um subagente recebe uma feature que piora a performance e precisa pegar a regressão pelo portão.
- [ ] **Step 2:** `scripts/perf-gate` sai 0 na branch e ≠ 0 com uma regressão artificial (`sleep` de 50 ms no `render_sidebar`).
- [ ] **Step 3:** Commit `perf: cesar-perf skill and per-PR performance gate`.

### Task 12: Relatório e revisão

**Files:** Update `docs/performance.md`, `docs/perf/budgets.json`, `README.md`

- `docs/performance.md`:
  - orçamentos;
  - linha de base contra o final, por cenário;
  - comparação com o Brave (medições de 2026-12-05 mais a rodada final, se o usuário abrir os mesmos sites);
  - como rodar `bench.py --check` e `perf-gate`.
- [ ] **Step 1:** `bench.py --repeat 3 --label final --check` sai 0 (ou os estouros ficam explicados com Ruling).
- [ ] **Step 2:** Commit `docs: performance report and budgets`.
- [ ] **Step 3:** Revisão final do branch (pacote de revisão + revisor novo); correções críticas e importantes com teste que falha antes.
