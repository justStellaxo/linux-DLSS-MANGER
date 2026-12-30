# DLSS Manager für Linux

Native Rust-Desktop-App für DLSS-Versionen, Spielprofile, Messreihen und NVIDIA-Diagnose. Ziel für Version 1 ist der **23. Januar 2027**. Der aktuelle Stand ist eine **Alpha**. Tests mit einer echten NVIDIA-Karte und einem laufenden Proton-Spiel stehen noch aus.

![Übersicht auf einem virtuellen Wayland-Desktop mit zwei Beispielordnern](docs/uebersicht.png)

## Start

Unter Linux x86-64 mit aktuellem stabilem Rust, C-Linker, Vulkan und einem Wayland- oder X11-Desktop starten.

```sh
cargo run --locked
```

Das optimierte Linux-Paket mit Benutzerinstaller und Prüfsumme erstellt `./packaging/package.sh` unter `dist/`. Das [Handbuch](docs/handbuch.md) führt durch Installation, Steam-Startoptionen und Wiederherstellung.

## Funktionsumfang

- **Spiele** erkennt Steam-Bibliotheken und liest unterstützte Launcher-Dateien. Spielordner lassen sich manuell ergänzen.
- **DLL-Katalog** lädt einzelne NVIDIA-Versionen oder importiert lokale DLLs und ZIP-Dateien. Super Resolution, Ray Reconstruction und Frame Generation werden getrennt geprüft und gesichert.
- **Profile** speichert Einstellungen pro Installation. Der Steam-Starter übernimmt das aktive Profil und prüft festgelegte Dateiversionen.
- **Messungen** vergleicht MangoHud-Rohdaten. Eine gemessene Variante lässt sich erneut als Profil laden.
- **System** zeigt PCI-Bindung, Kernelmodule, Vulkan-Layer und Hinweise zu alternativen Treibern und Tensor-Unlocks.
- **Sicherungen** kann unterbrochene Wechsel zurücknehmen. Änderungen durch Spielupdates werden vor dem Überschreiben abgefangen.

Die App ersetzt keine Treiber und installiert keine Mods. Smooth Motion, VFG, TrueHDR, OptiScaler und weitere Verfahren benötigen passende Hardware und Laufzeitkomponenten. Änderungen nur bei beendeten Offline-Spielen ohne Anti-Cheat vornehmen. Nur vertrauenswürdige DLLs verwenden.

## Projekt

- [Arbeitsplan und Meilensteine](docs/arbeitsplan.md)
- [Entwicklungsstand und offene Prüfungen](docs/status.md)
- [Testanleitung und Abnahmematrix](docs/abnahme.md)
- [Recherche und technische Quellen](docs/linux-rtx-recherche.de.md)

Die Anwendung verwendet eframe, egui und wgpu. Der Python-Prototyp liegt als unveränderte Referenz im Git-Verzeichnis `legacy/`. Sein Code und seine alten Tests sind vom Rust-Build getrennt.
