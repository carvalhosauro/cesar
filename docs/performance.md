# Performance

O Cesar precisa ser leve, e isso se prova com números. Este documento reúne os orçamentos, como medir e o que já foi medido e decidido.

## Como medir

| O quê | Comando | Tempo |
|---|---|---|
| **Portão de PR** (microbenchmarks + rápido + comparação com a `main` medida agora) | `scripts/perf-gate` | ~10 min no 1º do dia |
| Benchmark rápido (só fixtures locais) | `python3 scripts/bench.py --quick --check` | ~2 min |
| Benchmark completo, 3 execuções | `python3 scripts/bench.py --repeat 3 --label <rótulo> --check` | ~15 min |
| 20 sites reais (pico, 90 s, 5 min, gravações no banco) | `python3 scripts/bench.py twenty` | ~7 min |
| Comparar duas execuções | `python3 scripts/bench.py compare A.json B.json` | — |
| Perfil de CPU com pilhas | `scripts/profile.sh <cenário> [segundos]` | ~1 min |
| Contadores do próprio app | ferramenta MCP `perf_stats` (ou `CESAR_PERF=1`) | — |

**Antes de medir:**
- O benchmark roda numa instância separada (`CESAR_INSTANCE=bench`, app id e socket próprios): o Cesar do dia a dia pode ficar aberto. Mas não abra nem feche outro Cesar (ou app WebKit) durante uma medição: as bibliotecas compartilhadas dividem o PSS, e a memória medida muda ~30 MB sem mudança de código (`mem1`: 215 MB sozinho, 185 MB com outro Cesar aberto).
- Compare só execuções da mesma sessão: entre dias a memória variou 5–10 % no mesmo binário. Por isso o `perf-gate` compila e mede a `main` na hora.
- Para o `profile.sh`, rode uma vez `sudo sysctl kernel.perf_event_paranoid=1` (vale até reiniciar).
- O `bench.py` compila com `--profile profiling` (release, mais as tabelas de linha).

**Onde ficam os dados:**
- Cada execução vai para `docs/perf/history/<data>-<commit>-<rótulo>.json` (`"schema": 1`).
- Os perfis vão para `docs/perf/profiles/`.
- Os orçamentos estão em `docs/perf/budgets.json`.

**Cenários:**

| Cenário | O que faz | Métricas |
|---|---|---|
| `startup` | abre o app | `socket_ms` (app pronto), `first_frame_ms` (primeiro quadro da janela) |
| `idle0` | sem abas, parado | memória (PSS da árvore e da interface), CPU, wakeups, disco |
| `idle1` | 1 aba leve (fixture), parado | CPU, wakeups, disco |
| `mem1` | 1 aba leve | PSS total, da interface e do processo de página |
| `render` | abre 50 abas | redesenhos da lateral (p95, máx), salvamentos |
| `frame` | quadro da página da janela do agente renderizado fora da tela, 120 vezes | tempo por quadro (p50, p95) |
| `animate` | dobrar a lateral com 20 abas, passo a passo fora da tela, 5 vezes | pior quadro, quadros acima de 16,7 ms |
| `video` | vídeo 480p VP9 local, janela visível | CPU da árvore e da interface, quadros perdidos |
| `record` | grava 20 s da `form.html` com um clique a cada 2 s (janela do agente minimizada), depois `record_stop`, 8 s de espera e 60 s parado medidos (20 s com `--quick`), como o `idle1` | CPU da árvore e da interface, PSS, quadros gravados e pulados; `idle_after_*` = CPU e wakeups depois do `record_stop` |
| `twenty` | 20 sites reais | pico, 90 s, 5 min, processos de página, gravações no banco |

**Variáveis de ambiente:**
- `CESAR_PERF=1` liga os contadores desde a abertura.
- `CESAR_AGENT_VISIBLE=1` abre a janela do agente visível, sem minimizar (usada pelo cenário `video`).
- `CESAR_RECORD_MAX_SECONDS=<n>` encurta o limite de 5 min da gravação (só para o smoke).
- O `record` não entra no `--quick` e por isso o `perf-gate` não confere os orçamentos `record.*`. Ao mexer na gravação (`src/record/`, `agent_ops/record.rs`, o cursor no `agent_page.js`), rode `python3 scripts/bench.py --no-build --repeat 3 record` à mão e compare com esses orçamentos.
- O cenário `record` grava em `~/.cache/cesar-bench/run/videos` (via `XDG_CONFIG_HOME` com um `user-dirs.dirs` próprio: o GLib ignora a variável `XDG_VIDEOS_DIR` sozinha) e apaga o arquivo.

**Vídeo visível:** o KWin suspende janelas encobertas, e a página fica `hidden`. O cenário põe a janela do agente por cima (`keepAbove`) enquanto mede, e só consegue isso quando você não está usando outra janela; senão, o cenário é pulado com aviso.

## Orçamentos

Veja `docs/perf/budgets.json`. Eles são por processo. O processo da interface sem nenhuma página já usa ~110 MB de bibliotecas (GTK, libadwaita, WebKit, Mesa), então metas como "180 MB com uma aba" não dependem só do nosso código.

## Linha de base (2026-12-05)

Medições feitas antes deste plano, fora do repositório. Detalhes em `~/repo/me/cesar-perf/2026-12-05-medicoes.md`.

| Medida | Resultado |
|---|---|
| Abertura até o app pronto | 286 ms |
| Parado, sem abas | 137 MB, 0,02 % CPU |
| 1 aba leve | ~267 MB (página 120 MB) |
| 20 abas: pico / 90 s / 5 min | 2136 / 1333 / 766 MB |
| 20 abas parado | 0,57 % CPU, 9,8 wakeups/s |
| Vídeo 480p visível | 84–97 % de um núcleo (interface 42–47 %) |
| `Store::save` e `add_visit` (btrfs) | 10–12 ms cada, na thread da interface |

**Primeira execução do `bench.py`** (`docs/perf/history/2026-12-05-73f831b-baseline.json`, mediana de 3, build `profiling`):

| Métrica | Valor | Orçamento |
|---|---|---|
| `startup.first_frame_ms` | 374 | ≤ 450 |
| `startup.socket_ms` | 145 | — |
| `idle0.pss_mb` / `idle0.ui_mb` | 134,8 / 107,4 | — / ≤ 120 |
| `idle0.cpu_pct` / `idle1.cpu_pct` | 0,03 / 0,03 | ≤ 0,5 |
| `mem1.pss_mb` (página 97,8, interface 90,2) | 215,6 | ≤ 250 |
| `render.render_p95_us` (50 abas, 153 redesenhos, todos completos) | **9360** | — (ver orçamentos atuais em `budgets.json`) |
| `render.save_p95_us` | **76 766** | — |
| `video.cpu_pct` / `video.ui_cpu_pct` (1 execução, fixture local) | 39,3 / **30,9** | ≤ 60 / ≤ 10 |

**Contra o Brave** (mesmos 20 sites): −35 % de memória aos 90 s, −59 % aos 5 min, 6× menos CPU parado.

## Resultado do Plano 5 (2026-12-05)

`docs/perf/history/2026-12-05-ff15330-final.json`, mediana de 3, todos os orçamentos verdes (`bench.py --check` sai 0).

| Métrica | Antes | Depois |
|---|---|---|
| Recorte da página por quadro (`frame`, fora da tela) | 7443 µs | **1314 µs** |
| Vídeo 480p visível, interface (1 execução, antes) | 30,9 % de um núcleo | não medido (a janela precisa estar visível; rode `bench.py video` com a área de trabalho livre) |
| `Store::save` 50 abas (disco real) | ~12 ms (p95 da sessão: 77 ms) | **0,2 ms** (p95 da sessão: 355 µs) |
| Gravações no banco ao abrir 20 sites | 76 (47 já com WAL) | **12–14** |
| Redesenhos da lateral com 50 abas | 153 reconstruções | 51 reconstruções + 102 atualizações (p95 **246 µs**) |
| Pior quadro da animação de dobrar (20 abas) | não medido | 6,4 ms (0 acima de 16,7 ms) |
| Primeiro quadro | 374 ms | 249 ms |
| Parado (sem abas / 1 aba) | 0,03 % / 0,03 % | 0,0 % / 0,02 % |
| `mem1` (1 aba leve) | 215,6 MB | 226,7 MB (mesmo valor da `main` medida na mesma hora: a diferença é deriva do sistema, ver "Antes de medir") |
| 20 sites reais: pico / 90 s | 2136 / 1333 MB | ~2,2 GB / 634–1236 MB (varia com os sites; os processos extras são do WebKit, ver Decisões) |

**Fora do orçamento ou não medido:**
- `twenty.peak_mb` ≤ 1200 e `twenty.mb_90s` ≤ 900 não foram atingidos.
- O vídeo visível depois da correção não foi medido.
- A animação da paleta não é coberta pelo `perf_animate`.
- O cenário `render` usa histórico vazio: custos que crescem com o banco não aparecem nele.

## Gravação pelo agente (2026-12-06)

`docs/perf/history/2026-12-06-e82a238-record-fix2.json`, mediana de 3, build `profiling`, `bench.py --repeat 3 record`. Página `form.html` (~1020×784), janela do agente minimizada. "Antes" = primeira medição (`2026-12-06-641cee6-record.json`), antes de `lag-in-frames=0 threads=2` no `vp9enc` e de entregar os bytes do snapshot ao GStreamer sem cópia.

| Métrica | Antes | Depois | Orçamento |
|---|---|---|---|
| `record.cpu_pct` (árvore, durante a gravação) | 42,1 % de um núcleo | 46,2 % (6 execuções: 37–50 %) | ≤ 60 |
| `record.ui_cpu_pct` (snapshot, conversão e VP9 na interface) | 32,9 % | 34,0 % (28–37 %) | ≤ 45 |
| `record.pss_mb` (árvore; `mem1`: ~221) | 669,7 MB | **490,4 MB** | ≤ 560 |
| `record.ui_mb` (interface; `mem1`: ~93) | 379,5 MB | **206,1 MB** | — |
| `record.frames` / `record.frames_skipped` (20 s) | 302 / 0 | 303 / 0 (15,1 quadros/s) | — / ≤ 15 |
| `record.idle_after_cpu_pct` (60 s, 8 s depois do `record_stop`) | 0,03 % | **0,03 %** (`idle1`: 0,02 %) | ≤ 0,5 |
| `record.idle_after_wakeups_s` | 0,2 | 0,2 (`idle1`: 0,8) | — |
| `record.idle_after_ui_mb` | 192,0 MB | **118,3 MB** | ≤ 150 |

- **De onde vinha a memória:** o `vp9enc` guarda até 25 quadros à frente (`lag-in-frames`, padrão 25) e abre 8 threads. Medido fora do Cesar (`gst-launch-1.0`, 300 quadros 1020×784): RSS máximo 298 MB com o padrão, 137 MB com `lag-in-frames=0`, 125 MB com `lag-in-frames=0 threads=2`. Além disso, cada quadro (3,2 MB) era copiado uma vez a mais (`to_vec`) antes do GStreamer; agora os bytes do `TextureDownloader` vão direto quando não há preenchimento nas linhas.
- **Memória durante a gravação:** a interface sobe ~100 MB no primeiro segundo e fica estável (antes ~270 MB). Uma página lenta não faz crescer além disso (smoke: < 50 MB entre 3 s e 7 s de gravação de `heavy.html`).
- **Memória depois:** o `record_stop` não devolve tudo ao sistema. Quatro gravações seguidas de 8 s (sonda fora do bench, PSS da interface depois de cada uma): 130 → 160 → 204 → 264 → 307 MB (antes da correção: 132 → 174 → 395 → 624 → 845). Com `MALLOC_ARENA_MAX=1` a mesma sequência fica em 134 → 162 → 173 → 165 MB e para de crescer: é o malloc da glibc guardando as arenas das threads novas de cada pipeline, não um vazamento de objetos. Aceito: devolver isso exigiria `malloc_trim` (FFI, `unsafe`), que o projeto não usa. **Rever** se as pessoas passarem a gravar mais que uns poucos vídeos por sessão do Cesar, ou se o que uma gravação deixa na interface passar de 45 MB no bench (`record.idle_after_ui_mb` menos `mem1.ui_mb`: hoje 118 − 93 ≈ 25 MB; na sonda de quatro gravações, +44, +60 e +43 MB a partir da segunda).
- **Idle depois:** volta ao `idle1`. Numa versão do cenário com 5 s de espera e janela de 20 s deu 0,6 %: um resto passageiro do processo da página nos ~25 s seguintes ao `record_stop`, não um timer que ficou. Uma de seis execuções depois da correção deu 0,9 % (interface 0,63 %, 11 wakeups/s); as outras cinco, 0,0–0,23 %.
- **Página lenta** (`heavy.html`, laço de 200 ms a cada 250 ms): ~100 quadros e ~24 pulados em 8 s; o vídeo mantém a velocidade real.
- Tempo de quadro acima de 25 ms (`frames_over_25ms` do `perf_stats`) não serve aqui: ele mede só os quadros renderizados fora da tela pelo `perf_stats {frames}`/`perf_animate`, não a captura.

## Onde vai o tempo

**Vídeo visível, antes da correção** (`perf -g`): o processo da interface gastava 45 % renderizando.
- 27 %: `gsk_gpu_upload_cairo_op`. O recorte squircle da página (`push_fill`) era rasterizado pelo cairo na CPU, do tamanho da janela, e enviado à GPU a cada quadro.
- 14 %: o kernel alocando o buffer de upload novo (shmem).
- 10 %: o submit Vulkan.

A decodificação já é por hardware (`iHD_drv_video.so` no perfil, sem libvpx/dav1d); o custo restante do WebKit é o compositor e o JavaScript da página.

## Fontes periódicas e animações contínuas

Toda fonte que acorda o app sem ação do usuário tem dono e motivo. Parado, o Cesar fica em ~0,1 wakeup/s sem abas.

| Fonte | Onde | Frequência | Por quê | Com a janela escondida |
|---|---|---|---|---|
| Checagem de sono das abas | `window.rs` (`SLEEP_CHECK_SECONDS`) | 1 a cada 30 s por janela | abas ociosas dormem por tempo, não só por evento | continua (é o que libera memória de janelas esquecidas) |
| Salvamento da sessão e das visitas | `window/persist.rs` (`SAVE_DELAY_MS`) | uma vez, 4 s depois da primeira mudança | agrupa gravações | só quando algo muda |
| Pulso do ponto do agente (`agent-pulse`, CSS infinito) | `style.css` | por quadro, só enquanto o agente trabalha numa aba | mostra que o agente está ativo | o GTK não anima widgets de janela não mapeada |
| Timeouts do agente (confirmação, espera de carga, cursor) | `window/agent_ops*` | uma vez por chamada | — | — |
| Captura da gravação | `window/agent_ops/record.rs` (`TICK`) | a cada 66 ms, só entre `record_start` e o fim da gravação (removido ao encerrar) | quadros do vídeo (~15/s) | continua (a gravação funciona com a janela minimizada) |

## Decisões

| Decisão | Números | Commit |
|---|---|---|
| Modelo de cache `WebBrowser` em vez de `DocumentBrowser`: o cache HTTP em disco passa de 75 MB para até 1 GB por perfil (as 2 páginas de voltar/avançar não mudam) | 5 sites reais já ocupam 68–74 MB. Teste local com 120 MB de recursos, 2ª visita: 148 de 240 baixados de novo → **0**; 3,7 → **1,4 s**. Não acelera a 1ª visita. Com 5 sites não há diferença (8,6 × 8,5 s) | — |
| Animação de dobrar a lateral mantida (o `WidthClip` já evita refazer o layout da lateral) | `perf_animate fold` com 20 abas: pior quadro **6,4 ms**, 0 quadros acima de 16,7 ms em 5 execuções | Task 9 |
| Favicons guardados com no máximo 64 px | perfil real: 27 ícones, 1,7 MB decodificados (um de 512 px = 1 MB); com o limite, ≤ 16 KB cada | Task 8 |
| Lista de bloqueio compilada mantida inteira (EasyList + EasyPrivacy) | só **2 MB residentes** por processo de página (o arquivo de 47 MB é mapeado sob demanda); o processo de página leve é bibliotecas (libwebkitgtk 34 MB, LLVM do Mesa 13 MB, JSC 11 MB) + ~17 MB anônimos | — |
| Lateral: `render_diff::plan` decide entre nada, atualizar linhas no lugar (título, favicon, marca do agente) ou reconstruir (mudança estrutural, troca da aba ativa, navegação) | 50 abas abertas: 153 reconstruções → 51 reconstruções + 102 atualizações; atualização p95 **201 µs**; reconstrução segue ~9,4 ms (criar e destruir widgets) | Task 6 |
| Sono das abas também ao fim de cada carregamento e sob pressão de memória (`MemoryMonitor`); política pela RAM (> 8 GB: 6 abas, 10 min) | páginas leves: 4 processos estáveis (antes subiam até o timer de 30 s). Sites reais: pico ~2,2 GB e 6 processos aos 90 s seguem iguais; fechar todas as abas zera os processos, então os extras são das próprias abas (iframes e service workers em processo próprio, saída atrasada dos processos de abas dormidas), não cache nosso. 90 s varia de 634 a 1236 MB entre execuções | Task 5 |
| Banco em WAL + `synchronous=NORMAL`; sessão igual não é regravada; visitas em fila, gravadas junto com a sessão num único timer de 4 s (antes: debounce de 500 ms reiniciado a cada mudança) | `save` 50 abas no btrfs: ~12 ms → **0,2 ms**; sessão igual: 2 µs; 10 visitas: 0,08 ms; abrir 20 sites: 47 → **14** gravações (76 nas medições de partida) | Task 4 |
| Recorte squircle da página só nos 4 cantos (faixas retangulares no resto) | quadro fora da tela: p50 **7443 → 1207 µs**, p95 7886 → 1375 µs (`ab-old-clip` × `ab-new-clip`) | `a088769` |
