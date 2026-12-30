# DLSS Manager für Linux

Native Rust-Desktop-App für DLSS-Versionen, Spieleprofile und NVIDIA-Diagnose auf Linux. Ziel für Version 1 ist der **23. Januar 2027**. Der aktuelle Stand ist eine Vorabversion.

- [Verbindlicher Arbeitsplan und Abnahme](docs/arbeitsplan.md)
- [Funktionen, Quellen und Hardwaregrenzen](docs/linux-rtx-recherche.de.md)
- [Entwicklungsstand](docs/status.md)

## Aus dem Quellcode starten

Unter Linux mit einem aktuellen stabilen Rust-Toolchain, C-Linker, Wayland oder X11 und einem Vulkan-Treiber ausführen.

```sh
cargo run --locked
```

## Entwicklung

```sh
cargo fmt --check
cargo test --locked
cargo build --locked
```

Die Oberfläche verwendet eframe, egui und wgpu. Die Dateien des bisherigen Python-Prototyps liegen als Referenz unter [legacy](legacy/) und sind in der Git-Historie bei `6f2639c` verfügbar.
