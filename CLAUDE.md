# Cesar

Navegador para Linux em Rust (GTK4/libadwaita + WebKitGTK 6). Interface em português.

- **Performance:** toda mudança no app passa pela skill `cesar-perf` (`.claude/skills/cesar-perf/SKILL.md`) antes de ficar pronta, ir para PR ou merge. Conhecimento medido: `docs/performance.md`.
- **Guardrails:** `docs/guardrails.md` (camadas, tamanho de arquivo, lints, hooks).
- **Toolchain:** o shell pode exportar `RUSTUP_TOOLCHAIN`; use `env -u RUSTUP_TOOLCHAIN cargo …` para valer o `rust-toolchain.toml`.
- **Agente (MCP):** `docs/agent.md`. Testes de ponta a ponta: `python3 scripts/agent-smoke.py` (instância separada, pode rodar com o Cesar aberto).
