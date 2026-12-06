<p align="center">
  <img src="resources/logo/cesar-logo.svg" width="120" alt="Cesar, o gato">
</p>

<h1 align="center">Cesar</h1>

<p align="center">Navegador rápido e silencioso para Linux, feito em Rust com GTK4/libadwaita e WebKitGTK 6.<br>
O nome e o logo são do meu gato, o Cesar.</p>

<p align="center"><img src="docs/screenshots/janela.png" width="780" alt="Janela do Cesar"></p>

## O que ele tem

- **Lateral vertical** com abas fixadas, pastas e abas soltas. Ela dobra para uma
  coluna de ícones (Ctrl+S) e as abas podem ser arrastadas entre fixados e pastas.
- **Busca no estilo Spotlight** (Ctrl+T / Ctrl+L) para endereço, abas abertas e
  histórico, com **paleta de comandos** (Ctrl+K) e **histórico** (Ctrl+Y).
- **Perfis**, cada um com logins, histórico, abas, cor, busca padrão e bloqueio de
  anúncios próprios, e **janela anônima** (Ctrl+Shift+N) que não grava nada no disco.
- **Bloqueador de anúncios** embutido (EasyList/EasyPrivacy, atualizado diariamente).
- **Leve e medido**: abas ociosas dormem e recarregam ao voltar; parado, o Cesar fica perto
  de 0 % de CPU, e com os mesmos 20 sites usou 35–59 % menos memória que o Brave. Toda
  mudança passa por um portão de performance (`docs/performance.md`).
- **Zoom por site**, Ctrl+clique abre em segundo plano, clique do meio fecha a aba,
  e DevTools (F12).
- **Cantos squircle (G2)** em toda a interface e animações que saem do elemento que
  as abriu.

## Agentes de IA (MCP)

O Cesar vem com um servidor MCP. Agentes como o Claude Code navegam, leem a página,
clicam, digitam, tiram screenshot e usam console, rede e JS numa **janela do agente**
própria, sem os seus logins e sem atrapalhar o que você estiver fazendo.

<p align="center"><img src="docs/screenshots/agente.png" width="780" alt="Janela do agente com cursor virtual"></p>

- Perfil `agente` separado. A janela abre minimizada e as abas do agente abrem em
  segundo plano.
- Moldura roxa e faixa "Claude está navegando nesta aba" com **Parar**.
- Cursor virtual mostra onde o agente vai clicar.
- Grava demos em WebM (`record_start` / `record_stop`), com o cursor no vídeo.
- Pede sua permissão antes de enviar formulários, pagar ou baixar arquivos.

```sh
./scripts/install-dev.sh
claude mcp add cesar -- ~/.local/bin/cesar-mcp
```

Detalhes, ferramentas e segurança em [`docs/agent.md`](docs/agent.md).

## Compilar

Fedora:

```sh
sudo dnf install -y gtk4-devel libadwaita-devel webkitgtk6.0-devel sqlite-devel
cargo run --release
```

Instalar para o seu usuário (ícone, entrada no menu e `cesar-mcp`, sem sudo):

```sh
./scripts/install-dev.sh
```

Testes: `cargo test`. Ponta a ponta do agente: `scripts/agent-smoke.py`, com o Cesar
fechado.

## Atalhos principais

| Atalho | Ação |
|---|---|
| Ctrl+T / Ctrl+L | nova aba / editar endereço |
| Ctrl+K | comandos |
| Ctrl+Y | histórico |
| Ctrl+W / Ctrl+Shift+T | fechar aba / desfazer |
| Ctrl+D | fixar |
| Ctrl+S | dobrar a lateral |
| Ctrl+Tab | alternar abas recentes |
| Ctrl+Shift+N | janela anônima |
| Ctrl + / − / 0 | zoom do site |
| F12 | DevTools |

## Estado

Uso diário do autor, em desenvolvimento. Os próximos passos são presets de atalhos,
importação do Brave e Flatpak. O desenho e os planos estão em `docs/superpowers/`.

## Licença

[GPL-3.0-or-later](LICENSE).
