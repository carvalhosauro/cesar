# Guardrails

Checagens determinísticas: mesma entrada, mesmo veredito, em qualquer máquina e no CI.

## Setup local

```sh
lefthook install                      # hooks de git
cargo install --locked typos-cli cargo-machete
# opcional: gitleaks (sem ele, a busca de segredos só roda no CI)
```

O toolchain vem do `rust-toolchain.toml`. Se o shell exporta `RUSTUP_TOOLCHAIN`, ele passa por cima do arquivo.

## O que roda onde

| Quando | Checagem | Script / ferramenta |
|---|---|---|
| pre-commit (< 1 s) | formatação | `rustfmt --check` |
| | fronteiras de módulo | `scripts/check-arch.sh` |
| | tamanho de arquivo (ratchet) | `scripts/check-size.sh` + `scripts/size-baseline.txt` |
| | resíduos (dbg!, conflito, comentário narrando mudança, TODO sem issue) | `scripts/check-slop.sh` |
| | typos | `typos` (`_typos.toml`) |
| | segredos | `gitleaks`, se instalado |
| commit-msg | Conventional Commits | `scripts/check-commit-msg.sh` |
| pre-push | lints | `cargo clippy --all-targets -- -D warnings` |
| | testes | `cargo test` |
| | deps não usadas | `cargo machete` |
| CI | tudo acima + cargo-deny | `.github/workflows/` |

## Regras

- **Camadas:** GTK/WebKit só em `src/ui/`, `main.rs`, `webkit_factory.rs` e `adblock/blocker.rs`. `rusqlite` só em `store.rs`. Nada fora da UI importa `crate::ui`.
- **Tamanho:** arquivo `.rs` até 600 linhas. Os arquivos em `size-baseline.txt` só podem diminuir; quando diminuírem, baixe o número.
- **Funções:** até 80 linhas e complexidade cognitiva 15 (`clippy.toml`). As funções antigas que passam disso têm `#[expect(clippy::too_many_lines, reason = ...)]` e devem ser quebradas quando forem mexidas.
- **Exceções:** `#[expect(lint, reason = "...")]`, nunca `#[allow]`. `unwrap`/`expect`/`panic` fora de teste exigem esse `expect` com o motivo.
- **Emergência:** `LEFTHOOK=0 git commit ...` pula os hooks. O CI roda as mesmas checagens.
