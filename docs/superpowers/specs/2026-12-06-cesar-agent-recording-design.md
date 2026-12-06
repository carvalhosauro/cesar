# Gravação de demos pelo agente (MCP): design

## Intenção

O dono do Cesar quer **demos para mostrar**: um vídeo da página enquanto o agente navega, clica e digita, com o cursor virtual deslizando e pulsando nos cliques. O vídeo sai em **WebM**, pronto para compartilhar.

O estado atual não grava nada. O agente só tira `screenshot` (PNG), e o cursor virtual fica escondido nele de propósito.

## Metas

- Duas ferramentas MCP: `record_start` e `record_stop`. O `stop` devolve o caminho do `.webm`.
- O vídeo mostra a página e o cursor virtual com o pulso dos cliques.
- A gravação funciona com a página fora da tela (o "bastidor") e com a janela do agente minimizada.
- **Sem selo por padrão.** `record_start {badge: true}` liga o selo.
- Custo zero fora da gravação: nenhum timer, nenhuma alocação, nenhum pipeline existente depois do `record_stop`.

## Não metas

- Gravar a tela inteira, outras janelas ou o sistema.
- Áudio.
- Edição, cortes ou GIF.
- Uma opção persistente na interface para o selo. O `badge` é parâmetro de cada gravação.
- Gravar várias abas ao mesmo tempo.

## Antimetas

- A gravação não pode piorar o idle, o primeiro quadro nem o orçamento de memória (`scripts/perf-gate` precisa passar).
- Uma gravação esquecida não pode encher o disco nem ficar rodando para sempre.
- O cursor com o selo desligado não pode carregar nenhum texto nem cor que identifique o agente.

## Restrições

- Rust 2024, `unsafe_code = "forbid"`, lints do `Cargo.toml` e camadas de `docs/guardrails.md`.
- O WebKit só é tocado em `src/ui/` e nos poucos arquivos permitidos. O código de GStreamer fica atrás da mesma fronteira.
- A captura precisa sair do próprio WebKit (`WebView::snapshot`), porque a página está fora da tela.
- O projeto vai para Flatpak. O runtime do GNOME traz GStreamer e não traz `ffmpeg`.

## Abordagens consideradas

| | Como | Custo |
|---|---|---|
| A. `ffmpeg` externo | quadros por pipe para um processo | depende de o usuário ter ffmpeg; quebra no Flatpak |
| **B. GStreamer embutido (escolhida)** | crates `gstreamer` e `gstreamer-app`; pipeline `appsrc ! videoconvert ! vp9enc ! webmmux ! filesink` | o WebKitGTK já exige GStreamer, então não entra biblioteca nova no sistema; custa dependências Rust e compilação |
| C. PNGs em disco, codificar no `stop` | salva quadros e codifica no fim | só adia A ou B e ocupa disco |

Escolhida pelo dono: **B**, porque o Flatpak já traz GStreamer.

## Decisões do dono

- Demos para mostrar, em WebM, selo desligado por padrão, com opção de ligar.
- Abordagem B (GStreamer embutido).
- Nomes `record_start` e `record_stop`, parâmetro `badge`.

## Decisões minhas (o dono pode corrigir)

- **Quadros:** ~15 por segundo, tirados por um único timer que existe só durante a gravação. Cada quadro vem de `WebView::snapshot` da aba gravada.
- **Selo desligado:** a seta do cursor fica neutra (preta, contorno branco) e a etiqueta "Claude" some.
- **Selo ligado:** seta roxa com a etiqueta "Claude" e uma pílula "Agente de IA" no canto do vídeo.
- **Mudança do cursor:** quem decide o visual é o JS da página (`__cesar.cursorStyle(badge)`), não o Rust.
- **Limite:** 5 minutos por gravação; ao chegar, a gravação para sozinha e o arquivo fica válido.
- **Uma gravação por vez.** `record_start` com uma gravação em andamento responde erro. `record_stop` sem gravação responde erro.
- **Arquivo:** `$XDG_RUNTIME_DIR` não serve (tmpfs pequeno). Vai para a pasta Vídeos do usuário (`glib::user_special_dir`, que lê o `XDG_VIDEOS_DIR` de `~/.config/user-dirs.dirs`; a variável de ambiente sozinha é ignorada; sem ela, `~/Videos`) em `Cesar/` com nome `cesar-AAAA-MM-DD-HHMMSS.webm`.
- **Parar o agente** (botão Parar da faixa) também encerra a gravação, finalizando o arquivo.
- **Fechar a aba ou o Cesar** durante a gravação finaliza o arquivo (EOS) antes de sair.
- **Estados:** `ocioso`, `gravando`, `encerrada` (terminou sozinha: limite de 5 min, Parar ou aba fechada). Em `encerrada` o arquivo já está válido e o caminho fica guardado até o próximo `record_stop`, que o devolve e volta a `ocioso`. `record_stop` em `ocioso` é erro. `record_start` em `gravando` é erro; em `encerrada`, descarta o caminho guardado e começa outra gravação.
- **Parar não é contornado:** `record_stop` continua bloqueado enquanto o usuário não clicar em Permitir de novo, como toda chamada. Para o arquivo não ficar órfão, o Cesar mostra o caminho ao usuário numa notificação do sistema ("Gravação salva em …") quando uma gravação termina sozinha.
- **Aba gravada:** fixa no `record_start`, que aceita `tab` opcional como as outras ferramentas (padrão: a última aba usada pelo agente). `record_stop` não leva `tab`, porque só existe uma gravação por vez (ajuste feito ao escrever o plano). Trocar de aba depois não muda o vídeo. A aba fechada encerra a gravação.
- **Cursor e `screenshot`:** durante a gravação, `screenshot` não esconde o cursor, para ele não piscar no vídeo (o PNG também o mostra). O cursor continua visível entre as ações, como hoje.
- **Quem desenha o selo:** o JS da página, no mesmo shadow root do cursor (a pílula "Agente de IA" no canto e a etiqueta "Claude"). O CSS da página não alcança o shadow root, e ele usa o z-index máximo. O Rust não mexe em pixels.
- **Resolução:** em pixels CSS (escala 1×). Se a tela tiver fator de escala maior, o quadro é reduzido para o tamanho CSS. Teto de 1920×1080: acima disso, reduz mantendo a proporção.
- **Início do GStreamer:** `gst::init` só roda no primeiro `record_start` (não na abertura do Cesar), para não custar primeiro quadro nem memória. Se o `perf-gate` falhar por causa da dependência, a implementação para e reporta; os orçamentos não sobem para acomodar a gravação.
- **Tamanho do vídeo:** o da página no início, arredondado para par. Se a página mudar de tamanho, os quadros são redimensionados para o tamanho inicial.
- **Qualidade:** VP9 com `deadline=realtime` e `cpu-used` alto, para não pesar na CPU.
- **Falta de plugin** (`vp9enc` ou `webmmux` ausente): `record_start` responde erro claro, sem derrubar o Cesar.

## O que fica para quem constrói

- Estrutura de módulos (onde fica o código de captura e o de codificação), respeitando `scripts/check-arch.sh`, que provavelmente precisa conhecer o GStreamer.
- Versões exatas dos crates e dos pacotes `-dev` no CI (`ci.yml`, `quality.yml`, `deep-tests.yml`).
- Como testar sem display: núcleo puro (limites, estados, nome do arquivo, contagem de quadros) em testes unitários; pipeline com `videotestsrc` ou quadros sintéticos num teste de integração; e um cenário no `agent-smoke.py`.
- Medição: cenário novo `record` no `bench.py` (CPU, memória e quadros perdidos durante a gravação) e linha no `docs/performance.md`. O idle depois do `stop` precisa voltar ao valor anterior.
- Atualizar `docs/agent.md` (tabela de ferramentas e a nota de que o cursor entra no vídeo) e o `README.md`.
