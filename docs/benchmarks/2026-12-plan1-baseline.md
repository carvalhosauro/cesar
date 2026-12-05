# Plano 1 — fumaça e linha de base (2026-12-04)

Máquina: Fedora 43, KDE Plasma 6 Wayland, Intel Iris Xe, 8 GB, tela 1366×768 escala 1.
WebKitGTK 2.54.2, GTK 4.20.4, libadwaita 1.8.8. Build `--release`.

## Medido automaticamente

| Cenário | PSS | RSS | Processos |
|---|---|---|---|
| Cesar, sessão com 7 abas, só a ativa carregada (rust-lang.org) | 863 MB | 1155 MB | 4 |

| Mesmo cenário, depois de: cache "document browser", limite de memória por processo (1536 MB web / 512 MB rede, limpeza a 33%/50%) e sono de abas | **263 MB** | — | 3 |

Sono de abas: aba sem uso há 5 min dorme (página descarregada, recarrega ao voltar); no máximo 4 acordadas;
a ativa e as que tocam áudio nunca dormem. Ainda falta medir o ganho com várias abas abertas.

PSS = memória proporcional (bibliotecas compartilhadas divididas entre processos); RSS soma com duplicação.
O valor inclui buffers de GPU mapeados pelo driver Mesa/Vulkan nos processos do WebKit.

## Tamanho de renderização

Página de teste com caixa de 200 px CSS: desenhada com **200 px** na tela, `devicePixelRatio = 1`.
O Cesar não aplica zoom; o texto parece grande porque a tela é 1366×768 a 100% e o Brave do usuário
tem zoom por site (75–90% em vários). Falta implementar zoom (Ctrl +/−/0, por site, padrão configurável).

## Pendente (precisa do usuário)

- [ ] Gmail (logar, abrir e-mail), YouTube (vídeo + tela cheia), GitHub (logar, abrir repo): anotar avisos de navegador não suportado.
- [ ] Brave × Cesar com as mesmas 10 abas carregadas (comparação automática não identificou os processos do Brave).
- [ ] Rolagem com squircle × `CESAR_ROUNDED_CLIP=1` no inspetor (`GTK_DEBUG=interactive`), fps médio de 10 s cada.
