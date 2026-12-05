<p align="center">
  <img src="resources/logo/cesar-logo-160.png" width="120" alt="Cesar">
</p>

# Cesar

A small, fast and quiet web browser for Linux (Rust + GTK4/libadwaita + WebKitGTK 6).

## Build

```sh
sudo dnf install -y gtk4-devel libadwaita-devel webkitgtk6.0-devel sqlite-devel
cargo run --release
```

## Install for your user (dev build)

```sh
./scripts/install-dev.sh
```

Installs the icon and a menu entry pointing at `target/release/cesar` (no sudo).
