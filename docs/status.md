# Entwicklungsstand · 30. Dezember 2026

| Paket | Stand | Nachweis und nächster Schritt |
|---|---|---|
| A | Grundgerüst | Native Navigation und Pfadauflösung. 2 Rust-Tests bestanden. Fenstertest mit Weston und Vulkan über Lavapipe erfolgreich. |
| B | Basis umgesetzt | 6 Tests einschließlich Steam-Manifest, fünf weiterer Launcher-Formate, rekursiver Suche und simulierter Treiberbindung bestanden. Mehrere echte GPUs und die Ausführung im Flatpak sind noch zu prüfen. |
| C | Dateipfad getestet | 8 lokale Tests und 2 gesonderte Integrationsprüfungen erfolgreich. Live-Katalog mit FG-Abruf und isolierter Tausch von SR, RR und FG 310.9.16 mit verändertem Testanhang, Update-Konflikt und Wiederaufnahme. Keine DLL ausgeführt. |
| D | Profilstarter getestet | 13 lokale Modultests und ein Prozessstart mit kontrollierter Umgebung. Anti-Cheat-Marker verhinderten den zweiten Start. Steam, Proton und externe Layer auf Spielhardware bleiben offen. |
| E | Messauswertung umgesetzt | 16 reguläre Tests bestanden. CSV-Berechnung und Auswahl stabiler Messreihen mit synthetischen Daten geprüft. FG, HDR und Tensor-Leistung auf echter Hardware bleiben offen. |
| F | In Prüfung | 18 reguläre Tests einschließlich Zuordnung geladener Bibliotheken bestanden, Clippy mit Warnungen als Fehler sauber. Der isolierte DLL-Test bestätigt zusätzlich die Aufnahme der Originalversionen in den Katalog. Paket und Hardwareprüfung stehen noch aus. |
| G | Offen | Entwicklung wartet mit der Freigabe auf Hardwarebelege. |

## Oberflächentest

Das Hauptfenster wurde im virtuellen Wayland-Desktop mit 1200 × 800 Pixeln geprüft. Die überarbeitete Navigation verwendet beschriftete Symbole. Die Übersicht zeigt installierte Spiele, Grafikgeräte und den lokalen Katalog. Echte HiDPI-Bildschirme und X11 sind noch offen.
