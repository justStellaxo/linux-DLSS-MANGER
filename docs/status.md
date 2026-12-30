# Entwicklungsstand · 30. Dezember 2026

| Paket | Stand | Nachweis und nächster Schritt |
|---|---|---|
| A | Grundgerüst | Native Navigation und Pfadauflösung. 2 Rust-Tests bestanden. Fenstertest mit Weston und Vulkan über Lavapipe erfolgreich. |
| B | Basis umgesetzt | 6 Tests einschließlich Steam-Manifest, fünf weiterer Launcher-Formate, rekursiver Suche und simulierter Treiberbindung bestanden. Mehrere echte GPUs und die Ausführung im Flatpak sind noch zu prüfen. |
| C | Dateipfad getestet | 8 lokale Tests und 2 gesonderte Integrationsprüfungen erfolgreich. Live-Katalog mit FG-Abruf und isolierter Tausch von SR, RR und FG 310.9.16 mit verändertem Testanhang, Update-Konflikt und Wiederaufnahme. Keine DLL ausgeführt. |
| D | Profilstarter getestet | 13 lokale Modultests und ein Prozessstart mit kontrollierter Umgebung. Anti-Cheat-Marker verhinderten den zweiten Start. Steam, Proton und externe Layer auf Spielhardware bleiben offen. |
| E | Messauswertung umgesetzt | 16 reguläre Tests bestanden. CSV-Berechnung und Auswahl stabiler Messreihen mit synthetischen Daten geprüft. FG, HDR und Tensor-Leistung auf echter Hardware bleiben offen. |
| F | Linux-Paket geprüft, Hardware offen | 20 reguläre Tests, Live-Katalog und isolierter DLL-Test bestanden. Clippy und Formatierung fehlerfrei. Installation, Update und Fenstertest mit virtueller Grafik erfolgreich. Die Prüfung mit einem echten Proton-Spiel und einer RTX-Karte steht aus. |
| G | Offen | Entwicklung wartet mit der Freigabe auf Hardwarebelege. |

## Oberflächentest

Das Hauptfenster wurde im virtuellen Wayland-Desktop mit 1200 × 800 Pixeln geprüft. Die überarbeitete Navigation verwendet beschriftete Symbole. Die Übersicht zeigt installierte Spiele, Grafikgeräte und den lokalen Katalog. Echte HiDPI-Bildschirme und X11 sind noch offen.

## Lokales Paket

`1.0.0-alpha.1` für Linux x86-64 wurde als optimierter Build mit Benutzerinstaller und separater SHA-256-Prüfsumme erzeugt. Die Prüfung mit `packaging/check-install.sh` verwendete einen temporären Benutzerordner mit Leerzeichen. Der zweite Installationsdurchgang erhielt die Testdaten. Der installierte Profilstarter übergab das gespeicherte FPS-Limit an ein Testprogramm. Der Fenstertest öffnete alle sieben Ansichten auf Weston mit Lavapipe.

Das Paket ist lokal unter `dist/` verfügbar. Es enthält keine NVIDIA-Dateien oder installierten Mods. Es wurde kein GitHub-Release erstellt.

Das Projekt steht seit dem 30. Dezember 2026 unter der MIT-Lizenz. Neue Pakete enthalten `LICENSE` und die Lizenzhinweise der eingebundenen Pakete.

## Bis zur Freigabe offen

- Die Entwicklung prüft den Standardpfad auf einem freigegebenen Linux-Rechner mit RTX-Karte und Offline-Spiel. Der Entwicklungsserver besitzt keine NVIDIA-GPU. Der erste Nachweis soll den unveränderten Spielstart, den Wechsel, den aktiven DLSS-Indikator und die Rückkehr zum Original abdecken.
- Danach die Hardwarefälle der [Abnahmematrix](abnahme.md) dokumentieren. Besonders wichtig sind HDR am Monitor, Frame-Pacing, Reflex, die Abgrenzung von NVK und NVDriver, nächste Spielupdates, Flatpak und externe Mod-Versionen.
- Der aktuelle Funktionsumfang umfasst Startoptionen für bereits installierte Anbieter, lesende Treiberdiagnose, MangoHud-Import und die Auswertung externer Tensor-Messwerte. Eine aktive Funktion im Spiel erfordert einen Laufzeitnachweis. Ein Hardware-Unlock wird durch die App nicht durchgeführt.
