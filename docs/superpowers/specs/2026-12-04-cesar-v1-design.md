# Cesar — navegador para Linux · Design da v1

- **Data:** 2026-12-04
- **Status:** aguardando aprovação
- **Demo interativa (referência visual e de comportamento):** https://claude.ai/artifact/Cxu3mCNrTzaGtySARLzRoo
- **Inspiração:** Search (https://searchbrowser.app, MIT, Swift/AppKit) — usado como referência de comportamento, não de código.

Legenda: itens marcados **[decisão do Claude]** foram escolhidos por mim durante o design e não foram discutidos explicitamente; revise-os.

---

## 1. Intenção

Um navegador **pequeno, rápido e silencioso** para o dia a dia do dono (Fedora 43 KDE Plasma 6, Wayland, Intel Iris Xe, 8 GB RAM), com visual **macOS-like** coerente com o tema WhiteSur escuro já aplicado no sistema. Substitui o Brave no uso diário: **Gmail, YouTube e GitHub** são os sites que precisam funcionar perfeitamente.

Por quê: o Search mostrou que dá para ter um navegador leve usando o WebKit nativo do sistema em vez de embutir o Chromium. No Linux, o WebKitGTK é esse motor nativo. A organização em coluna lateral (estilo Arc/Search) e os atalhos de power user são o diferencial de uso.

Em seguida (v1.x), o Cesar ganha um **servidor MCP embutido** para agentes de IA navegarem nele com segurança.

## 2. Objetivos, não-objetivos e anti-objetivos

### Objetivos da v1
1. Ser o navegador diário: abrir Gmail, YouTube e GitHub sem quebras, com sessão restaurada ao reabrir.
2. Interface da demo: coluna lateral com fixados, pastas e abas; busca estilo Spotlight; comandos; histórico; perfis; janela anônima.
3. Leve: memória bem abaixo de Chrome/Zen com as mesmas abas; abertura instantânea quando "morno".
4. Bloqueio de anúncios antes do carregamento.
5. Atalhos completos (tabela na §6.10), todos editáveis.
6. Importar favoritos e histórico do Brave.

### Não-objetivos (ficam para depois)
- **MCP / agentes** → v1.x (a arquitetura da v1 deixa o terreno pronto; ver §8).
- **Proton Pass** → v2, por integração nativa com a CLI oficial (`pass-cli`), não por extensão.
- **Extensões do Chrome / WebExtensions** → talvez depois, como suporte parcial (§4.2).
- **Vários Spaces por perfil** → testado na demo e descartado: não escala com muitos Spaces e fica confuso na lateral compacta. **Um Space por perfil.** Organização por projeto é feita com **pastas**.
- Sincronização entre dispositivos, versão mobile, logo (o gato Cesar vem depois).
- Tradução de páginas, DRM (Netflix/Spotify Web não tocam no WebKitGTK).

### Anti-objetivos (se acontecer, falhou mesmo "funcionando")
- Ficar pesado: consumo de memória/CPU comparável ao Chromium.
- Ser barulhento: popups de "dica", onboarding insistente, notificações próprias.
- Perder abas ou sessão num fechamento/crash.
- Interface "genérica de Linux": animações ausentes, estados sem feedback, coisas que pulam de lugar.
- Atalho global que conflite com o KDE (a tecla Meta é do KRunner).

## 3. Restrições

| Restrição | Consequência |
|---|---|
| Motor **WebKitGTK 6** | Sem Widevine (DRM). Sem WebExtensions. Alguns sites do Google podem exigir ajuste de User-Agent. |
| KDE Plasma 6 + Wayland | App GTK4/libadwaita roda nativo; visual segue o tema escuro. Animações próprias da janela via GTK. |
| Hardware modesto (8 GB) | Abas dormem quando paradas; carregamento sob demanda. |
| Atalhos | Usar **Ctrl** onde o macOS usa ⌘. Nunca usar Meta sozinha. |
| Licença | Search é MIT; o Cesar não copia código dele, só a ideia. Licença do Cesar: **MIT** [decisão do Claude]. |

## 4. Abordagens consideradas

### 4.1 Como construir

| Abordagem | Prós | Contras | Decisão |
|---|---|---|---|
| **A. Portar o código do Search** | Reaproveitar | 155 mil linhas de Swift presas a AppKit/SwiftUI; inviável fora do macOS | ❌ |
| **B. Reescrever em Rust + GTK4/libadwaita + WebKitGTK 6** | Leve, binário único, nativo, mesmo motor do Search | Mais trabalho inicial; ecossistema gtk-rs menor | ✅ **escolhida** |
| C. Reescrever em Python + PyGObject | Primeira versão ~2× mais rápida de fazer | Menos robusto a longo prazo | ❌ (alternativa considerada) |
| D. Usar Chromium (CEF) ou Gecko | Extensões e DRM de graça | Pesado — contraria o motivo do projeto | ❌ |

### 4.2 Proton Pass e extensões

| Abordagem | Decisão |
|---|---|
| Integração nativa via `pass-cli` (autofill próprio do Cesar) | ✅ v2 |
| Suporte parcial a WebExtensions (scripts de conteúdo, página de fundo, storage, mensagens) | Talvez depois; a camada de scripts injetados da v1 serve de base |
| Trocar de motor | ❌ |

## 5. Stack

| Camada | Escolha |
|---|---|
| Linguagem | Rust (edição 2021, stable) |
| UI | GTK4 + libadwaita (`gtk4-rs`, `libadwaita-rs`); UI declarada em Blueprint ou em código [decisão do Claude: código Rust, sem Blueprint, para manter um só idioma] |
| Motor | WebKitGTK 6 (crate `webkit6`) |
| Persistência | SQLite (`rusqlite`), um banco por perfil |
| Async | `glib` main loop para UI; `tokio` só onde precisar (MCP na v1.x) |
| Bloqueio de anúncios | `WebKitUserContentFilterStore` com listas no formato do Safari, convertidas de EasyList/EasyPrivacy |
| Modo leitura | Readability.js (Mozilla), injetado |
| MCP (v1.x) | `rmcp` (SDK oficial em Rust) |
| Distribuição | Flatpak (manifesto próprio) + `cargo build` local |

## 6. Comportamento da v1

A demo é a especificação visual. Esta seção registra o que ela decidiu, para o builder não precisar abrir a demo para cada detalhe.

### 6.1 Janela
- Janela sem barra de título do sistema; botões fechar/minimizar/maximizar **à esquerda**, estilo macOS, no topo da coluna lateral.
- Conteúdo da página com cantos squircle de 6 px (concêntrico com a janela, ver §6.12) e margem de 8 px dentro da janela.
- Tema escuro. Fonte da interface: **Inter** (a mesma do sistema).

### 6.2 Coluna lateral (de cima para baixo)
1. Botões da janela · botão dobrar coluna (`Ctrl+S`) · voltar · avançar (desabilitado quando não há para onde ir).
2. **Barra de endereço** compacta: escudo verde + domínio da aba + contagem de bloqueios. Clique abre a busca (§6.4).
3. **Fixados** em grade de 4 colunas (ícones). Passar o mouse mostra um "−" no canto para desafixar. Sem fixados: área tracejada "Fixe abas aqui · Ctrl+D".
4. Divisor.
5. **Pastas** (sempre no topo da lista).
6. Divisor (só se houver pastas) · **"Nova aba"** · botão **"Limpar"** (arquiva abas soltas).
7. **Abas soltas** — **abas novas entram no topo**, logo abaixo de "Nova aba", nunca no fim.
8. Barra de ferramentas: histórico · dividir tela · agente (v1.x) · comandos.
9. **Seletor de perfil**: ponto colorido + nome + seta para cima.

Cada aba mostra, no hover: **fixar** (alfinete) e **fechar** (×). A aba ativa mantém o × visível.

### 6.3 Pastas
- **Coluna expandida:** clique expande as abas **para baixo**, recuadas, com animação de altura (técnica `grid-template-rows`/equivalente GTK `Revealer`). Só clique; hover não expande.
- **Coluna dobrada:** abre uma **lista à direita (flyout)** por intenção do mouse:
  - Velocidade > **0,5 px/ms** → só passando, não abre.
  - Cursor lento parado **300 ms** → abre (**200 ms** se outra lista já está aberta).
  - **Triângulo de segurança (estilo Linear):** enquanto o cursor vai em direção à lista, uma área invisível em triângulo (cursor → cantos superior e inferior da lista) fica por cima da coluna e bloqueia hover em outros itens. Some quando o cursor para (**220 ms**), volta para a esquerda ou chega na lista.
  - Saiu da pasta sem mirar na lista → fecha em **180 ms**; saiu da lista → **300 ms**.
  - Clique abre na hora e prende a lista até clicar fora (também resolve teclado).
- Esses tempos ficam como constantes nomeadas num só lugar.
- Pasta dentro de pasta: **não** (1 nível).

### 6.4 Busca estilo Spotlight (`Ctrl+T` nova aba · `Ctrl+L` editar endereço)
- Campo grande com foco; seções **"Pesquisar 'x'"** (mecanismo do perfil) · **Abas abertas** · **Histórico**.
- ↑↓ navega, Enter abre, Esc fecha; o hover do mouse move o mesmo destaque.
- Digitar uma URL navega direto.

### 6.5 Comandos (`Ctrl+K`)
Lista com busca de todas as ações, cada uma com seu atalho ao lado: nova aba, dobrar coluna, dividir tela, histórico, reabrir aba fechada, limpar abas, janela anônima, novo perfil, editar perfil atual, ir para outro perfil, simular/parar agente (v1.x).

### 6.6 Histórico (`Ctrl+Y`)
- Painel que entra pela direita, agrupado por dia, com busca. Clicar abre numa aba nova (no topo da lista).
- "Limpar histórico…" → última hora · hoje · tudo. Histórico é **por perfil**.

### 6.7 Perfis (um Space por perfil)
- **Perfil** = identidade: logins, cookies, cache, histórico, permissões, CSS por site, elementos escondidos, mecanismo de busca, nível do bloqueio. Implementado como uma `WebKitNetworkSession` + pasta de dados próprias.
- **Igual para todos:** atalhos, tema, configurações do app.
- **Seletor** (embaixo na lateral): abre lista **para cima** com busca já focada; ↑↓ percorre perfis, "Criar perfil “texto”" (quando a busca não encontra), "Criar perfil…" e "Janela anônima"; Enter ativa. Lápis de editar no hover.
- **Formulário de perfil:** nome, cor (6 opções), busca padrão (DuckDuckGo · Google · Kagi), bloqueio (Padrão · Rígido · Desligado). "Criar" desabilitado sem nome. Apagar pede **dois cliques** e apaga todos os dados do perfil; não dá para apagar o último perfil.
- A cor do perfil pinta os destaques (anel do fixado ativo, pastas, barra de carregamento).

### 6.8 Janela anônima (`Ctrl+Shift+N`)
- `WebKitNetworkSession` efêmera: nada vai para o disco.
- Lateral em tom roxo escuro + aviso "Janela anônima · Nada é salvo no disco". Sem fixados nem perfis.
- Fechar a janela apaga tudo.

### 6.9 Outros recursos da v1
- **Dividir tela** (`Ctrl+Alt+N`): duas páginas lado a lado.
- **Modo leitura** (`Ctrl+Shift+R`), **esconder elemento** (`Ctrl+Shift+H`, persistente por site), **CSS por site**, **vídeo flutuante** (`Ctrl+Shift+P`).
- **Bloqueio de anúncios** antes do carregamento; contagem por aba na barra de endereço.
- **Aviso com Desfazer** (toast, 4,2 s) para fechar aba, limpar abas, fixar/desafixar.
- **Arquivamento automático** de abas soltas sem uso (12 h · 1 dia · 1 semana · nunca; padrão 12 h [decisão do Claude]).
- **Sessão restaurada** ao abrir; **abas carregam só ao clicar**; **abas paradas dormem** (descarregam) após alguns minutos, exceto com áudio.
- **App "morno":** fechar a janela mantém o processo em segundo plano para reabrir instantâneo (desligável). Sair de verdade: **segurar `Ctrl+Q`** ~0,5 s.
- **Importar do Brave:** favoritos → fixados/pastas sugeridos; histórico → histórico do perfil.

### 6.10 Atalhos (todos editáveis)

| Atalho | Ação |
|---|---|
| `Ctrl+T` / `Ctrl+L` | Busca (nova aba / editar endereço) |
| `Ctrl+K` | Comandos |
| `Ctrl+S` | Dobrar/expandir coluna |
| `Ctrl+W` / `Ctrl+Shift+T` | Fechar aba / reabrir última |
| `Ctrl+D` | Fixar/desafixar |
| `Ctrl+1…9` | Ir para o fixado N |
| `Ctrl+Tab` | Aba anterior por ordem de uso |
| `Ctrl+Alt+N` | Dividir tela |
| `Ctrl+Y` | Histórico |
| `Ctrl+Shift+N` | Janela anônima |
| `Ctrl+Shift+R` / `H` / `P` | Leitura / esconder elemento / vídeo flutuante |
| `Ctrl+Shift+C` | Copiar URL |
| `Ctrl+Q` (segurar) | Sair |

**Presets de atalhos (planejado, pós-Plano 2):** para quem vem de outro navegador, o usuário escolhe um conjunto de atalhos: **Cesar** (padrão, a tabela acima), **Chrome**, **Firefox** ou **Brave** (presets), ou **cria o próprio** a partir de qualquer um deles. Ex.: `Alt+D`/`F6` para editar o endereço nos presets Chrome/Firefox. Guardado em `~/.config/cesar/`.

**Avisos empilhados (planejado):** avisos de ações diferentes se empilham (padrão "stacked toasts" da ref-library), cada um com o próprio Desfazer — exige histórico de desfazer por ação em vez do único slot atual. Até lá, cada aviso novo substitui o anterior.

### 6.11 Microinterações (padrão para todo o app)
- **Tooltips:** primeiro aparece em **450 ms**; depois, ao passar para outro botão, em **40 ms** (fade 80 ms); voltam ao normal após **700 ms** sem hover.
- **Entradas e saídas:** todo painel tem animação de entrada **e de saída** pelo caminho oposto (histórico desliza da/para a direita; busca, comandos e formulários aparecem/somem com leve escala; menu de perfis sobe/desce). Saída ~170–190 ms. Escolher um item fecha na hora.
- **Estados:** hover, pressionado (escala 0,96), foco visível, selecionado, desabilitado.
- **Carregamento:** barra fina (2 px) na cor do perfil no topo da página.
- Animar só transform/opacity; altura via mecanismo nativo de revelar.

### 6.12 Cantos (squircle G2 e raios concêntricos)
- **Todos os cantos da interface são contínuos (G2, "squircle")**, não arcos de círculo (G1, `border-radius`). A curvatura começa em zero e cresce até o raio, como nos cantos contínuos da Apple.
- Geometria: algoritmo de **corner smoothing do Figma** com suavização **0,6** (60%). Com suavização 0 o resultado é idêntico a um canto circular comum.
- **Raios concêntricos:** elemento arredondado dentro de outro usa `raio_interno = raio_externo − espaço_entre_eles` (mínimo 0).
- Raios base: janela **14 px** · moldura da página **6 px** (14 − 8 de margem) · menus, popovers, busca **14 px** · formulários (diálogos) **16 px** · fixados **10 px** · linhas de aba e botões **8 px**.
- A moldura da página também usa squircle; se a rolagem perder quadros por causa do recorte, cai para o canto arredondado nativo (G1) **só na moldura** — os demais elementos continuam G2.
- Os cantos externos da janela são desenhados pelo libadwaita/compositor e ficam com o arredondado nativo nesta versão [decisão do Claude: recortar a janela inteira exige reimplementar a sombra da janela].

## 7. Arquitetura

### 7.1 Módulos (um crate com módulos; workspace se crescer)
```
cesar/
  src/
    main.rs            # gtk::Application, ciclo de vida, modo "morno"
    window/            # janela, layout lateral + conteúdo, split
    sidebar/           # fixados, pastas (inline + flyout + intenção), abas, seletor de perfil
    palette/           # busca Ctrl+T/L e comandos Ctrl+K
    history_panel/
    profile/           # perfis, formulário, NetworkSession por perfil, anônima
    engine/            # wrapper do WebKitWebView: criação, sono/despertar, user scripts
    content/           # bloqueio (filtros), leitura, esconder elemento, CSS por site
    store/             # SQLite: esquema, migrações, repositórios
    import/            # Brave
    shortcuts/         # mapa de ações ↔ atalhos, editável
    motion/            # constantes de tempo e curvas (um só lugar)
  resources/           # CSS GTK, ícones, scripts injetados (readability.js etc.)
  filters/             # listas convertidas
```

### 7.2 Modelo de dados (por perfil, em `~/.local/share/cesar/profiles/<id>/`)
- `profile`(id, nome, cor, busca, nível_bloqueio)
- `pin`(tab_id, ordem)
- `folder`(id, nome, aberta, ordem) · `folder_tab`(folder_id, tab_id, ordem)
- `tab`(id, url, título, favicon, criada_em, usada_em, arquivada)
- `history`(id, url, título, visitada_em)
- `site_rule`(host, css, seletores_escondidos)
- Configurações globais e atalhos em `~/.config/cesar/` (TOML [decisão do Claude]).

### 7.3 Camada de scripts injetados
Um só mecanismo (`WebKitUserContentManager` + mundo de script isolado) para: modo leitura, esconder elemento, CSS por site e, na v1.x, leitura de página para o MCP. Na v2 o autofill do Proton Pass usa a mesma camada.

## 8. MCP (v1.x — preparado, não entregue na v1)

```
Agente ──stdio──▶ cesar-mcp (ponte) ──socket Unix + token──▶ Cesar
                                         └─▶ sessão de automação do WebKit (eventos reais)
```
- **Ferramentas:** navegar · abas (listar/abrir/fechar) · ler página (árvore de acessibilidade compacta) · screenshot · clicar/digitar (via automação do WebKit, não eventos JS) · rodar JS · console · rede.
- **Segurança:** perfil exclusivo do agente por padrão (sem seus logins) · borda roxa + aviso "Claude está navegando nesta aba" com **Parar** · confirmação antes de enviar formulário, pagar ou baixar · token obrigatório no socket.

## 9. Critérios de sucesso da v1
1. Gmail, YouTube (incl. vídeo em tela cheia) e GitHub funcionam logados, sem aviso de navegador não suportado.
2. Fechar e reabrir mantém fixados, pastas, abas e logins.
3. Com 20 abas abertas (a maioria dormindo), memória total bem abaixo do Brave com as mesmas abas — medir e registrar.
4. Todos os atalhos da §6.10 funcionam e são editáveis.
5. Todas as microinterações da §6.11 presentes (checagem visual contra a demo).

## 10. Deixado para quem implementar
- Ordem exata de construção das telas e divisão em PRs.
- Detalhes de estilo GTK (CSS do app) desde que sigam a demo.
- Escolha do conversor de EasyList para o formato de filtro do Safari.
- Política exata de sono das abas (tempo, limite de memória).
- Estratégia de User-Agent para sites do Google, se necessário.
- Formato dos dados de importação do Brave (lido do perfil local do Brave).
