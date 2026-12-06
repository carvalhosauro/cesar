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
| antes do PR | performance (orçamentos + comparação com a `main`) | `scripts/perf-gate`, skill `cesar-perf`, `docs/performance.md` |
| CI (`ci.yml`) | fmt, clippy, testes, cargo-deny, orçamentos headless (`tests/perf_micro.rs`) | |
| CI (`quality.yml`) | scripts acima, commits, typos, machete, shellcheck, actionlint, zizmor, gitleaks, relatório de complexidade | |
| CI (`deep-tests.yml`) | cobertura do núcleo ≥ 93%, mutantes nas linhas alteradas, duplicação ≤ 1% | `cargo llvm-cov`, `cargo mutants --in-diff`, `jscpd` |

## Regras

- **Camadas:** GTK/WebKit só em `src/ui/`, `main.rs`, `webkit_factory.rs` e `adblock/blocker.rs`. GStreamer (`gst::`, `gstreamer::`, `gstreamer_app::`) só em `src/record/encoder.rs`. `rusqlite` só em `store.rs`. Nada fora da UI importa `crate::ui`.
- **Tamanho:** arquivo `.rs` até 600 linhas. Os arquivos em `size-baseline.txt` só podem diminuir; quando diminuírem, baixe o número.
- **Funções:** até 80 linhas e complexidade cognitiva 15 (`clippy.toml`). As funções antigas que passam disso têm `#[expect(clippy::too_many_lines, reason = ...)]` e devem ser quebradas quando forem mexidas.
- **Exceções:** `#[expect(lint, reason = "...")]`, nunca `#[allow]`. `unwrap`/`expect`/`panic` fora de teste exigem esse `expect` com o motivo.
- **Emergência:** `LEFTHOOK=0 git commit ...` pula os hooks. O CI roda as mesmas checagens.

## Testes profundos (núcleo puro, sem UI)

- **Cobertura:** piso de 93% de linhas (era 94,7% quando o guardrail entrou). Só sobe.
- **Mutantes:** o `cargo mutants` altera as linhas mudadas na PR (troca `>` por `>=`, `&&` por `||`, corpo por `Default::default()`…). Se os testes continuam passando, falta teste. Os equivalentes ficam em `exclude_re` no `.cargo/mutants.toml`, com o motivo.
  Rodar local: `TMPDIR=~/.cache/mutants cargo mutants -f src/arquivo.rs` (o `/tmp` em tmpfs não comporta as cópias do build).
- **Duplicação:** `npx jscpd@5.4.3`, config em `.jscpd.json`.
