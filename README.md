# DLSS Manager für Linux

Native Rust-Desktop-App für DLSS-Versionen, Spielprofile, Messreihen und NVIDIA-Diagnose. Ziel für Version 1 ist der **23. Januar 2027**. Der aktuelle Stand ist eine **Alpha**. Tests mit einer echten NVIDIA-Karte und einem laufenden Proton-Spiel stehen noch aus.

![Übersicht mit erfundenen Beispielspielen auf einem virtuellen Wayland-Desktop](docs/uebersicht.png)

## Start

Unter Linux x86-64 mit aktuellem stabilem Rust, C-Linker, Vulkan und einem Wayland- oder X11-Desktop starten.

```sh
cargo run --locked
```

Das Paket mit Benutzerinstaller und Prüfsumme braucht glibc 2.28 oder neuer. Die haben zum Beispiel Debian ab 10, Ubuntu ab 18.10, Fedora ab 29 und RHEL ab 8. Es entsteht im GitHub-Ablauf „Package“. Für den eigenen Rechner genügt `./packaging/package.sh --local`, das Ergebnis liegt unter `dist/`. Das [Handbuch](docs/handbuch.md) führt durch Installation, Steam-Startoptionen und Wiederherstellung.

## Funktionsumfang

- **Spiele** erkennt Steam-Bibliotheken und liest unterstützte Launcher-Dateien. Spielordner lassen sich manuell ergänzen. „Letzter Lauf“ zeigt, welche Einstellungen die Protokolle eines Spielstarts bestätigen.
- **DLL-Katalog** lädt einzelne NVIDIA-Versionen oder importiert lokale DLLs und ZIP-Dateien. Er prüft die Signatur von NVIDIA. Super Resolution, Ray Reconstruction und Frame Generation lassen sich einzeln wechseln, Streamline nur als ganzer Satz.
- **Profile** speichert Einstellungen pro Installation. Der Steam-Starter übernimmt das aktive Profil und prüft festgelegte Dateiversionen.
- **Messungen** vergleicht MangoHud-Rohdaten. Eine gemessene Variante lässt sich erneut als Profil laden.
- **System** zeigt PCI-Bindung, Kernelmodule, Vulkan-Layer und Hinweise zu alternativen Treibern.
- **Unlocks** zeigt, welche Freischaltungen eine NVIDIA-Karte hat, und schreibt Skripte zum Einrichten und Zurücknehmen. Ausführen musst du sie selbst.
- **Sicherungen** kann unterbrochene Wechsel zurücknehmen. Änderungen durch Spielupdates werden vor dem Überschreiben abgefangen.

Die App ersetzt keine Treiber und installiert keine Mods. Smooth Motion, VFG, TrueHDR, OptiScaler und weitere Verfahren benötigen passende Hardware und Laufzeitkomponenten. Änderungen nur bei beendeten Offline-Spielen ohne Anti-Cheat vornehmen. Nur vertrauenswürdige DLLs verwenden.

## Projekt

- [Arbeitsplan und Meilensteine](docs/arbeitsplan.md)
- [Entwicklungsstand und offene Prüfungen](docs/status.md)
- [Testanleitung für den ersten Test mit einer RTX-Karte](docs/testanleitung.md)
- [Abnahmematrix für Version 1](docs/abnahme.md)
- [Recherche und technische Quellen](docs/linux-rtx-recherche.de.md)

Die Anwendung verwendet eframe, egui und wgpu. Der Python-Prototyp liegt als Referenz im Git-Verzeichnis `legacy/`. Sein Programmcode blieb unverändert. Sein Code und seine alten Tests sind vom Rust-Build getrennt.

## Lizenz

DLSS Manager steht unter der [MIT-Lizenz](LICENSE), einschließlich des Prototyps unter `legacy/`. Die eingebundenen Rust-Pakete und Schriften behalten ihre eigenen Lizenzen. Das Linux-Paket enthält deren Angaben und Texte in `THIRD-PARTY-NOTICES.txt`. `packaging/package.sh` erzeugt diese Datei bei jedem Paketbau aus `Cargo.lock` und der verwendeten Rust-Toolchain.

NVIDIA-DLLs, Grafiktreiber und externe Mods gehören nicht zum Projekt und liegen dem Paket nicht bei. Für sie gelten die Lizenzen der jeweiligen Anbieter, auch wenn die App eine DLL auf Anforderung herunterlädt. Die Kernelmodule gpu-unlock und turing-unlock sind eigenständige Projekte unter GPL-2.0. Die App enthält sie nicht.
