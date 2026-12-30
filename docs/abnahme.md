# Abnahme für Version 1

Zieltermin 23. Januar 2027. Die Prüfung umfasst den Standardpfad auf realer Hardware sowie getrennt dokumentierte Experimente. Ein fehlender Hardwaretest bleibt offen. Der aktuelle Stand steht im [Statusbericht](status.md). Für den ersten Durchlauf auf einem echten Rechner gibt es eine [Testanleitung Schritt für Schritt](testanleitung.md).

## Reproduzierbare lokale Prüfung

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --no-fail-fast
cargo build --release --locked
target/release/dlss-manager --version
target/release/dlss-manager --diagnose
target/release/dlss-manager --smoke-test
./packaging/package.sh --local
./packaging/check-install.sh dlss-manager-1.0.0-alpha.4-linux-x86_64.tar.gz --local
```

Der Fenstertest öffnet auf einem vorhandenen Desktop alle acht Seiten und schließt anschließend. `check-install.sh` prüft Installation, Update über eine ältere Version und Deinstallation in einem temporären Benutzerverzeichnis. Die regulären Tests verwenden temporäre Ordner, synthetische Spiele, Treiber und CSV-Daten. Zwei zusätzliche Tests laufen getrennt.

- `cargo test --locked live_catalog -- --ignored` kontaktiert GitHub und prüft die offizielle FG-Version aus dem NVIDIA-Tag v310.9.16.
- `DLSS_TEST_DLLS="$PWD/testdata" cargo test --locked real_dll_transaction -- --ignored` liest aus dem angegebenen Verzeichnis die drei x86-64-DLLs von NVIDIA. Die Tests verändern ausschließlich Kopien im temporären Verzeichnis. Sie starten keine DLL. Die Daten gehören nicht in Git.

## Protokoll je Testgerät

Erfassen, welche GPU und welcher Bildschirm tatsächlich für das Spiel benutzt werden. Dazu Distribution, Kernel, Modulvariante und Version, Vulkan-Treiber, Desktop, HDR-Zustand, Spielbuild, Proton, DXVK-NVAPI, Streamline, DLL-Versionen und Profilname festhalten. Keine Benutzerpfade, Seriennummern, Steam-Konto-IDs oder Rohprotokolle veröffentlichen.

| Fall | Vorgehen | Erwartetes Ergebnis |
|---|---|---|
| Paket | Prüfsumme, Installation, Start, erneute Installation mit gespeichertem Profil | Desktop-Eintrag funktioniert. Profil und Sicherungen bleiben erhalten. |
| Deinstallation | Profilstarter in Steam eintragen, eine DLL tauschen, `dlss-manager-uninstall` starten. Danach mit `--delete-data` vor und nach der Wiederherstellung. | Das Spiel wird genannt. Daten bleiben ohne Option erhalten und werden mit getauschter DLL nicht gelöscht. |
| Steam | Zweite Bibliothek und Flatpak getrennt prüfen | Spiel, Build, Installationsort und Prefix korrekt oder als unbekannt ausgewiesen. |
| Steam als Flatpak | Beide Freigaben mit dem angezeigten Befehl erteilen, Spiel starten, Freigaben zurücknehmen | Der Profilstarter läuft, „Letzter Start über den Profilstarter“ nennt den Start. Ohne Freigaben nennt die App den Grund. |
| Andere Launcher | Je ein Spiel von Heroic, Faugus, Lutris und Bottles und eine lokale Desktop-Datei | Ordner stimmen. Desktop-Befehle werden beim Scan niemals ausgeführt. |
| Treiber | NVIDIA Open, nvdriver mit Bridge und Nouveau/NVK unter getrennten Testbedingungen | Bindung pro PCI-Gerät, Modulvariante, Vulkan und fehlende Rechte korrekt angezeigt. |
| Tensor-Leistung | Nur auf einem bereits eingerichteten Testsystem, je drei identische GEMM-Läufe vor und nach einem externen Wechsel, zusätzlich Resume prüfen | Meldungen, Datentyp und Messwerte stimmen. Keine Ableitung der Spieleleistung aus TFLOPS. |
| Original | Offline-Spiel starten, Szene aufwärmen, drei Referenzläufe | DLSS-Anzeige und Spielversion dokumentiert. |
| Versionswechsel | SR isoliert wechseln, RR und FG nur in passenden Titeln prüfen, Spiel neu starten | Nur ausgewählte Komponenten ändern sich. DLSS-Anzeige, Datei- und Profilversion vergleichen. |
| Letzter Lauf | Spiel mit aktivem Profil über den Profilstarter starten, danach **Neu auswerten** | Datum, Runner und Profil stimmen. „Im Protokoll bestätigt“ passt zu dem, was im Spiel zu sehen ist. |
| Streamline | Nur in einem Spiel mit passender Hauptversion den ganzen Satz wechseln, danach zurück | Alle Dateien des Ordners wechseln gemeinsam. Startet das Spiel nicht, holt „Original des Spiels“ den alten Stand zurück. |
| Natives Linux-Spiel | Neuere Bibliothek freigeben und aktivieren, danach zurück | Die neue Datei liegt neben der alten, vorhandene Dateien und Verknüpfungen bleiben gleich. Das Original entfernt sie wieder. |
| Signatur | Eine nicht signierte und eine veränderte Datei importieren | Nicht signierte Dateien brauchen eine Freigabe, veränderte lehnt die App ab. |
| Aufräumen | Nach mehreren Wechseln Sicherungen und Katalog aufräumen | Gebrauchte Einträge bleiben. Der Rückweg zum Original funktioniert danach noch. |
| Profile verwalten | Aktives Profil umbenennen, exportieren, importieren, löschen | Umbenennen ändert am Spiel nichts. Löschen holt vorher die Originale zurück. |
| Geschützter Titel | Ausschließlich Scan und Vorschau | Blockierte Änderungen bleiben ohne Dateiwirkung. |
| Rückkehr | Absichtlich unterbrochene Gruppe im Testordner und getrennt ein simuliertes Update | Unveränderte Originale wiederherstellbar. Fremder Dateistand wird erhalten. |
| Frame Generation | Integriertes FG, Smooth Motion oder VFG jeweils einzeln testen | Bildrate, Bildfehler, HUD, Latenz und aktives Verfahren dokumentiert. |
| HDR | SDR-Testszene mit TrueHDR, native HDR-Szene separat, Kombination mit VFG | HDR-Ausgabe am Display bestätigt, korrekte Layer-Reihenfolge, keine Doppelkonvertierung. |
| Messung | CSV mit bekanntem Messpunkt importieren, Profil laden und neu anwenden | Empfehlung nur bei stabilen, vergleichbaren Läufen. Version und Bildqualität manuell gegenprüfen. |

Für jede Zeile Tester, Datum, Ergebnis und offene Abweichungen erfassen. Experimente ohne belastbaren Beleg bleiben ausdrücklich als solche markiert. Voraussetzung für den Wechsel von Alpha auf 1.0 ist ein belegter Standardablauf von der Installation über einen echten Proton-Spielstart bis zur Wiederherstellung auf RTX-Hardware.
