# Cesar — Plano 5: Performance e uso de recursos Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** O Cesar vira um navegador leve com números para provar: orçamentos de memória, CPU, abertura e fluidez medidos por script, otimizações guiadas por essas medidas, e uma rotina (skill do projeto + portão por PR) que obriga toda feature a medir e não piorar.

**Architecture:** Primeiro medir. Contadores leves dentro do app (`src/perf.rs`, desligados por padrão, expostos pela ferramenta MCP `perf_stats`) somados a um script de benchmark (`scripts/bench.py`) que dirige um build de release pelo MCP e lê `/proc`. Depois otimizar só o que os números apontarem, nesta ordem de suspeita: redesenho total da lateral, salvamento total da sessão, abas e processos acordados demais, trabalho na abertura. Cada otimização guarda o número de antes e o de depois em `docs/performance.md`.

**Tech Stack:** Rust, gtk4-rs, webkit6, rusqlite, gio (`MemoryMonitor`), Python 3 (scripts), `perf` (já instalado). Branch `plan-05-performance`.

**Spec:** `docs/superpowers/specs/2026-12-04-cesar-v1-design.md` §9 critério 3 ("memória total bem abaixo do Brave") e §10 ("política exata de sono das abas"). O plano de acabamento (presets de atalhos, Brave, Flatpak) passa a ser o Plano 6.

## Global Constraints

- **Máquina de referência:** Fedora 43, Intel Iris Xe, 8 GB, tela 1366×768. Todas as medidas usam **build de release**.
- **Orçamentos** (falham o `bench.py --check`):
  - abertura até o primeiro quadro: ≤ 450 ms, com o cache de disco quente;
  - CPU parada, 1 aba estática, janela visível: ≤ 0,5 % de um núcleo, média de 60 s, árvore de processos inteira;
  - CPU parada com 20 abas: ≤ 1 %;
  - memória (PSS da árvore) com 1 aba (`example.com`): ≤ 180 MB;
  - memória com 20 abas (lista do `load-test.py`, depois de assentar): ≤ 650 MB;
  - redesenho da lateral com 50 abas: p95 ≤ 2 ms; durante um carregamento, ≤ 1 redesenho por quadro;
  - animações (dobrar a lateral, paleta, pasta): zero quadros perdidos a 60 Hz, onde perdido = intervalo > 25 ms;
  - salvamento: nenhuma gravação em disco quando nada da sessão mudou.
- O benchmark grava JSON em `docs/perf/<data>-<rótulo>.json`. `--check` compara com `docs/perf/budgets.json` e sai ≠ 0 se algum orçamento estourar.
- Contadores de performance custam zero quando desligados: um `Cell<bool>` checado antes de medir, sem alocação.
- Nenhuma otimização entra sem o número de antes e o de depois.
- **Toda execução do benchmark fica no histórico** (`docs/perf/history/<data>-<commit>-<rótulo>.json`). O formato é estável e versionado (`"schema": 1`), para comparar qualquer commit com qualquer outro.
- **Dois níveis de medida:**
  - *headless*: microbenchmarks em `cargo test --release`, sem GUI; rodam em segundos e no CI;
  - *GUI*: `bench.py`, que dirige o app pelo MCP; roda na máquina de referência antes de cada merge.

## Review Focus

1. **Lateral atualizada parcialmente fica errada** (título, favicon ou ativo de uma aba não aparecem, ou aparecem na aba errada depois de mover, fixar ou fechar). Mudança estrutural sempre reconstrói tudo. (Task 3: `diff_detects_structural_changes`, `diff_lists_only_changed_rows`)
2. **Salvamento pulado perde dados**: fechar o app logo depois de uma mudança mantém a mudança. (Task 4: `unchanged_session_is_not_written`, `any_change_is_written`)
3. **Pressão de memória adormece a aba que você está usando ou que toca áudio**: nunca. (Task 5: `pressure_never_sleeps_active_or_audio`)
4. **Adiar trabalho da abertura atrasa o bloqueio de anúncios na primeira página**: o filtro já compilado é aplicado antes da primeira página carregar. (Task 6: verificado pelo `bench.py` com a fixture de anúncio)
5. **Benchmark instável** (variação > 15 % entre execuções iguais) dá falso alarme. Mediana de 3 execuções, e o orçamento tem folga. (Task 1: `bench.py --repeat 3`)

---

### Task 1: Medir — contadores no app e benchmark

**Files:** Create `src/perf.rs`, `scripts/bench.py`, `docs/perf/budgets.json`; Modify `src/lib.rs`, `src/agent/tools.rs`, `src/ui/window.rs`, `src/main.rs`, `Cargo.toml`

**Interfaces — Produces:**
- `perf.rs` (puro):
  - `pub struct Histogram` (amostras em µs, até 4096 em anel); `record(us: u64)`; `summary() -> Summary { count, p50, p95, max }`.
  - `pub struct Counters { pub renders: Histogram, pub saves: Histogram, pub frames: FrameStats, pub save_skips: u64, … }`.
  - `pub struct FrameStats` com `record_interval(us)` e `dropped(threshold_us) -> u64`.
  - `pub fn enabled() -> bool`: `CESAR_PERF=1` ou ligado pela ferramenta.
- Ferramenta MCP `perf_stats {reset?: bool}`: contadores em JSON, mais `startup_ms` e o PID do app. É a 15ª do catálogo; atualizar `catalog_has_all_tools`.
- Ferramenta MCP `perf_animate {what: "fold" | "palette"}`: roda a animação na janela do agente medindo os quadros (frame clock `after-paint`). Responde `{frames, dropped, worst_ms}`.
- `main.rs`: guarda o instante de início; no primeiro `after-paint` da primeira janela, registra `startup_ms`.
- `Cargo.toml` `[profile.release]`: `lto = "thin"`, `codegen-units = 1`, `strip = true`. Registrar o tamanho do binário antes e depois.
- `bench.py`:
  - cenários `startup`, `idle1` (1 aba, 60 s), `idle20`, `mem1`, `mem20`, `render` (50 abas → `perf_stats`), `animate`;
  - opções `--repeat N` (mediana), `--label`, `--check`, `--brave` (instruções e medida do PSS da árvore do Brave se ele estiver aberto com os mesmos sites);
  - CPU por `utime+stime` de `/proc/<pid>/stat` em toda a árvore; memória por PSS de `smaps_rollup`;
  - por processo: wakeups (trocas de contexto voluntárias e involuntárias de `/proc/<pid>/status`), threads, bytes lidos e gravados (`/proc/<pid>/io`) e número de processos do WebKit;
  - cada execução vira um JSON no histórico (`schema`, commit, data, máquina, cenários, mediana e dispersão), e `bench.py compare A B` mostra a diferença entre duas execuções;
  - `--quick`: só `startup`, `idle1` e `mem1` (cerca de 2 min), para o portão de PR.
- [ ] **Step 1: Testes** — `histogram_percentiles` (1..100 → p50 = 50, p95 = 95, max = 100), `histogram_ring_keeps_recent`, `frame_stats_counts_dropped` (intervalos 16, 17, 40, 16 com limite de 25 → 1), `catalog_has_all_tools` com 15 ferramentas e `perf_stats` presente.
- [ ] **Step 2–4:** FAIL → implementar → `cargo test --lib` PASS.
- [ ] **Step 5:** `python3 scripts/bench.py --repeat 3 --label baseline` gera `docs/perf/2026-12-05-baseline.json` e imprime a tabela. Registrar a linha de base em `docs/performance.md`.
- [ ] **Step 6:** Commit `perf: in-app counters, perf tools and release benchmark`.

### Task 2: Perfil de CPU (perf + flamegraph) e lista de alvos

**Files:** Create `scripts/profile.sh`, `docs/performance.md` (seção "Onde vai o tempo")

- `profile.sh <cenário>`: `perf record -g --call-graph dwarf` no PID do Cesar enquanto o `bench.py` roda o cenário (`load` = abrir 10 abas; `idle` = 60 s parado). Gera `perf report --stdio` resumido (top 25 símbolos do processo `cesar`) e um flamegraph SVG se `inferno` estiver disponível (`cargo install inferno`, perguntando antes de instalar).
- [ ] **Step 1:** Rodar `load` e `idle`; registrar os 10 maiores consumidores do processo `cesar` em `docs/performance.md`, com a ação proposta para cada um (ou "WebKit, fora do nosso controle").
- [ ] **Step 2:** Se a lista contradisser a ordem das Tasks 3–6, registrar uma Ruling no ledger e reordenar. **Step 3:** Commit `perf: CPU profiling script and first findings`.

### Task 3: Lateral incremental

**Files:** Create `src/model/render_diff.rs`; Modify `src/model/mod.rs`, `src/ui/sidebar_view.rs`, `src/ui/window.rs`

**Interfaces — Produces:**
- `pub struct RowState { id, title, url_site, active, icon_key: Option<u64>, working, arriving }`.
- `pub struct Snapshot { structure: Vec<StructItem>, rows: HashMap<TabId, RowState>, folded: bool }`, com a ordem de pins, pastas (com aberta/fechada), soltas e o modo dobrado.
- `pub enum RenderPlan { Nothing, Rows(Vec<TabId>), Rebuild }`.
- `pub fn plan(prev: Option<&Snapshot>, next: &Snapshot) -> RenderPlan`. Estrutura diferente → `Rebuild`; senão as linhas com estado diferente; nada → `Nothing`.
- `SidebarView::update_rows(&self, rows: &[(&Tab, RowState)], icons)`: troca só o conteúdo (título, favicon, classe ativa, ponto do agente) das linhas guardadas por `TabId` no último render. `render` continua sendo o caminho de `Rebuild`.
- `render_sidebar` monta o `Snapshot`, chama `plan` e escolhe o caminho; conta cada caminho nos contadores.
- [ ] **Step 1: Testes** — `diff_detects_structural_changes` (mover, fixar, fechar, abrir pasta, dobrar → `Rebuild`), `diff_lists_only_changed_rows` (título de uma aba → `Rows([id])`; ativo trocado → as duas), `same_snapshot_is_nothing`.
- [ ] **Step 2–4:** FAIL → implementar → PASS.
- [ ] **Step 5:** `bench.py render` antes e depois: p95 ≤ 2 ms com 50 abas, e durante o carregamento de 10 abas, redesenhos totais ÷ quadros ≤ 1. **Step 6:** Commit `perf: update only the sidebar rows that changed`.

### Task 4: Salvar só quando muda, e barato

**Files:** Modify `src/store.rs`, `src/ui/window.rs`; Test `tests/store_test.rs`

**Interfaces — Produces:**
- `Store` guarda o hash (`u64`, `DefaultHasher` sobre o conteúdo salvo) da última sessão gravada.
- `pub fn save(&mut self, s: &Sidebar) -> Result<bool, StoreError>`: `false` quando o hash é igual, sem tocar no disco.
- Conexão em `journal_mode=WAL` e `synchronous=NORMAL`, também para o histórico.
- `record_visit` agrupado: visitas na fila gravadas a cada 2 s numa transação, e no fechamento.
- [ ] **Step 1: Testes** — `unchanged_session_is_not_written` (salvar duas vezes → a segunda retorna `false` e o `mtime` do banco não muda), `any_change_is_written` (título alterado → `true` e o `load` devolve o novo título), `wal_mode_is_on`, `queued_visits_survive_close`.
- [ ] **Step 2–4:** FAIL → implementar → PASS (`cargo test`).
- [ ] **Step 5:** `bench.py idle20` mostra os saves e o `save_skips` antes e depois; gravações em disco por minuto parado (`/proc/<pid>/io` `write_bytes`) registradas. **Step 6:** Commit `perf: skip unchanged session saves; WAL; batched history`.

### Task 5: Sono das abas calibrado pela memória do sistema

**Files:** Modify `src/sleep.rs`, `src/ui/window.rs`

**Interfaces — Produces:**
- `pub enum Pressure { None, Low, Critical }`.
- `pub fn policy_for(total_ram_mb: u64, pressure: Pressure) -> SleepPolicy`:
  - ≤ 8 GB e sem pressão: `max_awake` 4, ocioso 5 min;
  - > 8 GB: 6 abas, 10 min;
  - `Low`: 2 abas, 1 min;
  - `Critical`: só a ativa e as que tocam áudio.
- `tabs_to_sleep` nunca escolhe a aba ativa nem uma que toca áudio.
- `gio::MemoryMonitor::dup_default()` → `low-memory-warning` vira `Pressure` e uma checagem imediata. RAM total lida de `/proc/meminfo`.
- Janela minimizada por mais de 10 min: dorme tudo, menos áudio e as abas em uso pelo agente.
- [ ] **Step 1: Testes** — `policy_scales_with_ram`, `pressure_tightens_policy`, `pressure_never_sleeps_active_or_audio`.
- [ ] **Step 2–4:** FAIL → implementar → PASS.
- [ ] **Step 5:** `bench.py mem20` antes e depois (orçamento 650 MB). **Step 6:** Commit `perf: tab sleep follows system memory and pressure`.

### Task 6: Abertura e trabalho ocioso

**Files:** Modify `src/ui/window.rs`, `src/main.rs`, `src/adblock/blocker.rs`

- Depois do primeiro quadro (idle de prioridade baixa):
  - leitura e checagem das listas do bloqueador (o filtro já compilado é carregado antes, para valer na primeira página — Review Focus 4);
  - servidor do agente;
  - pedido de favicons das abas que não estão visíveis.
- Auditoria de timers e animações contínuas. Toda fonte periódica (`timeout_add*`) e toda animação CSS infinita passa a ter dono e motivo, registrados em `docs/performance.md`. As que rodam sem necessidade com a janela escondida param (exemplo: o pulso do agente só enquanto visível).
- Checagem de sono das abas a cada 30 s só quando há mais de uma aba carregada.
- [ ] **Step 1:** Implementar; `cargo test` PASS.
- [ ] **Step 2:** `bench.py startup idle1 --repeat 3`: abertura ≤ 450 ms e CPU parada ≤ 0,5 %. A fixture de anúncio (`scripts/fixtures/ad.html` com `.ADBox`) continua bloqueada na primeira carga. **Step 3:** Commit `perf: defer startup work; no idle wakeups`.

### Task 7: Memória do próprio processo e do WebKit

**Files:** Modify `src/webkit_factory.rs`, `src/ui/window.rs`; Update `docs/performance.md`

- Medir a memória do processo `cesar` (sem os processos do WebKit) com 50 abas. Se passar de 60 MB, achar os maiores consumidores. `heaptrack` só se o usuário aprovar instalar; senão, contagens por estrutura no `perf_stats` (texturas de favicon, linhas, entradas do log de rede).
- Favicons: guardar texturas de no máximo 32 px (reduzir as maiores) e liberar as de abas fechadas.
- WebKit:
  - testar `WebContext` com `set_web_process_count_limit`/modelo de processos, se disponível no webkit6 0.6;
  - testar os limites de memória (1536 MB / 512 MB) contra 1024 / 384 no `mem20`, sem quebrar o YouTube em tela cheia (verificação manual);
  - registrar os valores escolhidos e os números.
- [ ] **Step 1–2:** Implementar o que os números indicarem; `cargo test` PASS. **Step 3:** `bench.py mem1 mem20 --repeat 3` dentro do orçamento. **Step 4:** Commit `perf: smaller favicons and calibrated WebKit memory limits`.

### Task 8: Fluidez das animações

**Files:** Modify `src/ui/sidebar_view.rs`, `src/ui/palette.rs`, `src/ui/width_clip.rs` (conforme os números)

- `bench.py animate` (`perf_animate fold`/`palette`, 5 execuções) dá os quadros perdidos. Se perder quadros: evitar relayout por quadro (o `WidthClip` muda `width_request` a cada quadro, o que força medida e alocação da lateral inteira) e trocar por transformação no snapshot, com a largura final aplicada só no fim.
- [ ] **Step 1:** Medir. **Step 2:** Corrigir até zero quadros perdidos a 60 Hz. **Step 3:** Commit `perf: animations without dropped frames`.

### Task 9: Microbenchmarks headless e CI

**Files:** Create `tests/perf_micro.rs`, `.github/workflows/ci.yml`

- `tests/perf_micro.rs` (só com `--release`, ignorados no debug), cada um com orçamento:
  - `render_plan` (diff da lateral, 500 abas): ≤ 0,2 ms;
  - `store_save_unchanged`: ≤ 0,1 ms;
  - `store_save_50_tabs`: ≤ 5 ms;
  - `search_rank` (1000 entradas de histórico): ≤ 2 ms;
  - `adblock_convert` (EasyList inteira): ≤ 1,5 s.
  
  Mediana de 20 rodadas; falha se passar do orçamento × 1,5 (folga para a máquina do CI).
- CI no GitHub Actions: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`, e `cargo test --release --test perf_micro`, com as dependências GTK/WebKit do Fedora num container `fedora:43`.
- [ ] **Step 1: Testes** — os microbenchmarks acima, que passam localmente. **Step 2:** Workflow verde num push do branch (`gh run watch`). **Step 3:** Commit `ci: build, tests and headless perf budgets`.

### Task 10: Skill `cesar-perf` e portão por PR

**Files:** Create `.claude/skills/cesar-perf/SKILL.md`, `.claude/skills/cesar-perf/reference.md`, `.github/pull_request_template.md`, `scripts/perf-gate`; Modify `AGENTS.md`/`CLAUDE.md` do projeto (criar se não houver)

- Escrita com a skill `superpowers:writing-skills` (testada com um subagente antes de valer).
- `SKILL.md`, carregada sempre que uma feature ou PR toca o app:
  1. antes de codar, ler os orçamentos e os pontos quentes conhecidos;
  2. ao terminar, `scripts/perf-gate` (microbenchmarks + `bench.py --quick --check`, comparando com a última execução da `main` no histórico);
  3. se piorou mais de 5 % em qualquer métrica, ou estourou o orçamento: perfilar (`scripts/profile.sh`), explicar a causa no PR e corrigir, ou justificar com aprovação explícita;
  4. colar a tabela do `compare` no PR.
- `reference.md`, o conhecimento acumulado:
  - como cada métrica é medida e onde costuma ir o tempo (WebKit contra o nosso código);
  - receitas de profiling (perf/flamegraph, `perf_stats`, `perf_animate`, Web Inspector, inspetor do GTK);
  - armadilhas do GTK/WebKit já encontradas: relayout por quadro, animações CSS infinitas, views escondidas sem tamanho, salvamentos repetidos, fontes periódicas sem dono;
  - a tabela de decisões com os números que as justificaram.
- `scripts/perf-gate`: roda tudo, imprime a tabela, sai ≠ 0 se algo regrediu, e salva a execução no histórico com o rótulo da branch.
- Template de PR com a seção "Performance": tabela do `compare` e checkbox "perf-gate passou".
- `CLAUDE.md` do projeto: "Toda mudança no app passa pela skill `cesar-perf` antes do merge."
- [ ] **Step 1:** Escrever a skill (writing-skills: cenário de teste com um subagente que recebe uma feature que piora a performance e precisa pegar a regressão pelo portão). **Step 2:** `scripts/perf-gate` sai 0 na branch e ≠ 0 com uma regressão artificial (`sleep` de 50 ms no redesenho). **Step 3:** Commit `perf: cesar-perf skill and per-PR performance gate`.

### Task 11: Relatório, alarme de regressão e revisão

**Files:** Update `docs/performance.md`, `docs/perf/budgets.json`, `README.md` (números reais)

- `docs/performance.md` com:
  - orçamentos;
  - linha de base contra o final, com a tabela de cada cenário;
  - comparação com o Brave (o usuário abre os mesmos 20 sites; `bench.py --brave` mede);
  - como rodar `bench.py --check` antes de cada merge.
- [ ] **Step 1:** `bench.py --repeat 3 --label final --check` sai 0. **Step 2:** Commit `docs: performance report and budgets`. **Step 3:** Revisão final do branch (pacote de revisão + revisor novo); correções críticas e importantes com teste que falha antes.
