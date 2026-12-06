# Agentes de IA no Cesar (MCP)

O Cesar tem um servidor MCP: agentes como o Claude Code navegam, leem, clicam,
digitam e tiram screenshot numa **janela do agente** separada, sem tocar nos seus
perfis nem atrapalhar o que você está fazendo.

## Ligar

```sh
scripts/install-dev.sh            # instala cesar-mcp em ~/.local/bin
claude mcp add cesar -- ~/.local/bin/cesar-mcp
```

O Cesar precisa estar aberto. Sem ele, as ferramentas respondem "Cesar não está aberto".

## Como funciona

```
Agente ──stdio (MCP)──▶ cesar-mcp ──socket Unix + token──▶ Cesar (janela do agente)
```

- Socket `$XDG_RUNTIME_DIR/cesar/agent.sock`. O token (`agent.token`, arquivo `0600`
  numa pasta `0700`) é novo a cada início do Cesar. Sem o token certo: `unauthorized`.
- A janela do agente usa o perfil `agente`, com pasta própria e sem os seus logins.
  Ela abre **minimizada**, para não roubar o foco.
- O agente abre abas **em segundo plano** e não troca a aba que você está vendo.
  Páginas que ele usa fora da tela ficam num "bastidor" invisível, do tamanho da
  página, onde renderizam e aceitam screenshot sem aparecer.
- Enquanto você olha uma aba do agente:
  - a página ganha moldura roxa;
  - aparece a faixa "Claude está navegando nesta aba" com **Parar**.

  Parar faz toda chamada (inclusive a que está em curso) responder "O usuário parou
  o agente no Cesar", até você clicar em **Permitir de novo**.
- Na lateral, a aba em que o agente está trabalhando tem borda roxa e um ponto que
  pulsa. A marca some 6 s depois da última chamada.
- Antes de clicar ou digitar, um **cursor virtual** roxo ("Claude") desliza até o
  alvo e pulsa na ação. Ele fica fora dos screenshots do agente, menos durante
  uma gravação (ver [Gravação](#gravação)).

## Permissões

O agente pede permissão antes de:
- enviar formulário (clique no botão de envio, `type` com `submit`, Enter num campo);
- fazer pagamento (formulário com campos `autocomplete="cc-*"`);
- baixar qualquer arquivo.

A pergunta aparece na faixa, mesmo que você esteja em outra aba, e também como
notificação do sistema ("Ver no Cesar"). Sem resposta em 120 s, conta como negado.

## Ferramentas

| Ferramenta | O que faz |
|---|---|
| `tabs_list` | abas da janela do agente (id, título, url, ativa) |
| `tab_open {url?}` | abre aba em segundo plano e espera carregar (até 30 s) |
| `tab_close {tab}` | fecha |
| `navigate {url \| to: back/forward/reload, tab?}` | navega e espera carregar |
| `read_page {interactive_only?, tab?}` | esboço da página, uma linha por elemento com `[ref]` |
| `get_text {tab?}` | texto da página (até 20 000 caracteres) |
| `screenshot {tab?}` | PNG da parte visível |
| `record_start {badge?, tab?}` | começa a gravar a aba em WebM (selo desligado por padrão) |
| `record_stop` | encerra a gravação e devolve o caminho do `.webm` |
| `click {ref, tab?}` | clica |
| `type {ref, text, submit?, tab?}` | preenche o campo (e envia, com permissão) |
| `press_key {key, tab?}` | Enter, Escape, Tab, setas… |
| `scroll {dy \| ref, tab?}` | rola |
| `run_js {code, tab?}` | roda JS na página e devolve JSON |
| `console {clear?, tab?}` | últimas 200 mensagens de console e erros |
| `network {clear?, tab?}` | últimas 300 requisições (método, status, tipo) |

Sem `tab`, vale a aba em que o agente trabalhou por último (`"agent": true` em
`tabs_list`). O agente não abre arquivos locais (`file:`).

Limites conhecidos:
- Se a página muda de tamanho durante uma gravação (janela redimensionada), o vídeo
  mantém o tamanho do início e o conteúdo sai esticado ou achatado.
- Cliques e digitação são eventos disparados por JS, não input real do WebKit
  (`isTrusted` é falso). Alguns sites podem ignorá-los.
- Os `[ref]` ficam como atributos `data-cesar-ref` na página, porque o estado do
  script isolado não persiste entre chamadas. Se a página copiar ou esconder um
  ref, o agente recebe erro e precisa chamar `read_page` de novo.
- O pedido de permissão cobre botões de envio (inclusive `type` inválido, label e
  `formaction`) e envios de formulário por script durante uma chamada, que são
  bloqueados. Um POST via `fetch`/XHR feito pela página não é coberto.
- Se a ponte não recebe resposta em 200 s, ela avisa que a ação pode ter sido
  executada; não diz que o Cesar está fechado.

## Gravação

`record_start` grava a página da aba em vídeo para demos; `record_stop` encerra e
devolve o caminho do arquivo.

- **Destino:** a pasta Vídeos do usuário em `Cesar/cesar-AAAA-MM-DD-HHMMSS.webm`. O
  GLib a lê de `XDG_VIDEOS_DIR` em `~/.config/user-dirs.dirs` (uma variável de ambiente
  `XDG_VIDEOS_DIR` sozinha é ignorada); sem ela, `~/Videos`. VP9, ~15 quadros por segundo, no tamanho
  da página em pixels CSS (até 1920×1080).
- **Limite:** 5 minutos. Ao chegar, a gravação para sozinha e o arquivo fica válido.
- **Gravação sem quadros:** se ela termina antes do primeiro quadro (um `record_stop`
  logo depois do `record_start`, ou a aba fechada na hora), não fica arquivo e o
  `record_stop` responde erro: espere um instante depois do `record_start`.
- **Uma por vez:** `record_start` com uma gravação em andamento é erro, e `record_stop`
  sem gravação também.
- **Estados:** ocioso, gravando e encerrada. A gravação encerra sozinha pelo limite,
  pelo Parar, ao fechar a aba gravada ou ao fechar o Cesar. Encerrada, o arquivo já
  está pronto e o caminho fica guardado até o próximo `record_stop`. Um `record_start`
  nesse estado descarta o caminho guardado e começa outra.
- **Parar:** encerra a gravação, mas não libera o agente. O `record_stop` continua
  bloqueado até você clicar em **Permitir de novo**. Por isso, quando a gravação
  termina sozinha, o Cesar mostra uma notificação do sistema com o caminho
  ("Gravação salva em …").
- **Cursor:** o cursor virtual entra no vídeo, com o deslizar e o pulso dos cliques,
  mesmo com a janela do agente minimizada. Durante a gravação o `screenshot` também o
  mostra.
- **Selo:** desligado por padrão. A seta fica neutra (preta, contorno branco), sem a
  etiqueta "Claude" e sem nada que identifique o agente. Com `badge: true`, a seta
  fica roxa com "Claude" e aparece a pílula "Agente de IA" no canto do vídeo.
- **Custo:** só existe timer e pipeline enquanto grava (~45 % de um núcleo numa
  página leve). Depois do `record_stop` a CPU volta ao idle, mas parte da memória
  usada fica com o processo até ele fechar. Os números estão em
  `docs/performance.md` (cenário `record`).

## Testes

- `scripts/agent-smoke.py`: ponta a ponta, numa instância separada (pode rodar com o
  Cesar aberto). Cobre a gravação (arquivo válido, cursor sem selo depois de navegar,
  selo, aba fechada, limite encurtado por `CESAR_RECORD_MAX_SECONDS`, página lenta,
  iframe que muda de largura). O botão Parar não é coberto: a ponte não o alcança.
- `scripts/agent-call.py TOOL '{json}'`: chama uma ferramenta.
- `scripts/load-test.py`: 20 abas, memória.

## Memória com 20 abas (spec §9.3)

Medido em 2026-12-05 (Fedora 43, Intel Iris Xe, 8 GB). Build de debug, perfil
`agente` sem logins, 20 sites abertos pela ponte e 90 s de espera:

| processo | qtd | PSS (MB) |
|---|---|---|
| WebKitWebProcess | 5 | 745 |
| cesar | 1 | 66 |
| WebKitNetworkProcess | 1 | 29 |
| bwrap / xdg-dbus-proxy | 25 | 3 |
| **total** | | **843** |

Só 4–5 abas ficam acordadas; as outras dormem pela política de sono e recarregam
quando você as abre. Para comparar, abra os mesmos 20 sites no Brave, espere 90 s e
some o PSS dos processos dele (por exemplo com `smem -P brave`).
