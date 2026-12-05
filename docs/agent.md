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
  alvo e pulsa na ação. Ele fica fora dos screenshots do agente.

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

## Testes

- `scripts/agent-smoke.py`: ponta a ponta, com o Cesar fechado antes (instância única).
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
