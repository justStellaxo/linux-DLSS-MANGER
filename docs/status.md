# Entwicklungsstand · 30. Dezember 2026

Geprüft wurde bisher ausschließlich mit nachgebauten Spielordnern, Launcher-Dateien, Rechnern und Protokollen sowie mit Kopien echter NVIDIA-DLLs. Steam, Proton, externe Layer und RTX-Karten waren an keinem Test beteiligt.

| Paket | Stand | Nachweis und nächster Schritt |
|---|---|---|
| A | Abgeschlossen | Native Oberfläche, Datenordner, Seitennavigation. Fenstertest mit Weston und Vulkan über Lavapipe. |
| B | Umgesetzt | Steam mit weiteren Bibliotheken und von Hand hinzugefügten Spielen, Heroic, Lutris, Bottles, Faugus und Desktop-Einträge. Spielordner und Runner werden erkannt. Treiber, Karten und Freischaltungen erkennt die Bibliothek `gpu-unlocker`, auch bei mehreren Karten. |
| C | Umgesetzt, Erweiterung in Arbeit | Tausch mit Journal, Sicherung und Prüfung vor und nach jedem Schreibvorgang. Wiederherstellung pro Datei. Isolierter Tausch mit SR, RR und FG 310.9.16 bestanden, keine DLL ausgeführt. In Arbeit sind die Signaturprüfung und weitere Komponenten. |
| D | Umgesetzt | Aktivieren wechselt DLLs und Profil in einem Schritt. Der Starter meldet jedes Problem sichtbar. Startoptionen richten sich nach der Proton- oder Wine-Version, die das Spiel startet. Die Versionsgrenzen stammen aus den Quellen der Projekte, eine Wirkung im Spiel ist nicht geprüft. |
| E | Messauswertung umgesetzt, Laufnachweis in Arbeit | MangoHud-Import und Vergleich stabiler Messreihen mit synthetischen Daten. Die Auswertung der Protokolle eines Spielstarts ist fertig, die Verbindung mit Starter und Oberfläche ist in Arbeit. |
| F | In Arbeit | Paket, Installation, Update und Deinstallation geprüft. Lizenzhinweise vollständig. Es fehlt die Prüfung mit einem echten Proton-Spiel auf einer RTX-Karte. |
| G | Offen | Wartet auf den Hardwarenachweis. |

## Tests

Auf dem aktuellen Stand laufen 194 Tests der App und 57 der Bibliothek `gpu-unlocker`, alle erfolgreich. Clippy und Formatierung sind fehlerfrei. Der Tausch mit echten NVIDIA-DLLs und der Abruf aus dem Live-Katalog laufen als gesonderte Prüfungen. Die Testreihe lief auch auf einem GitHub-Rechner durch, zuletzt mit einem Stand vom selben Tag.

## Prüfung des gesamten Programms

Eine vollständige Durchsicht am 30. Dezember fand 32 Fehler. Ein Weg, auf dem Originaldateien verloren gehen, war nicht darunter.

**Behoben**

- Anti-Cheat wurde übersehen, wenn ein Launcher nur das Programm statt des Spielordners nannte. Die Merkmale waren lückenhaft.
- Ein unterbrochener Tausch ließ sich nach einem Spielupdate nicht mehr abschließen.
- Der Starter hielt Spiele ohne sichtbaren Grund an.
- Profile ließen sich aktivieren, obwohl die DLLs nicht dazu passten.
- Ein beschädigtes Profil sperrte alle Profile des Spiels. Profile hingen von der Reihenfolge interner Listen ab.
- Volle Datenträger, mehrere Fenster, das Schließen während eines Tauschs und laufende Steam-Updates waren nicht abgesichert.
- Vorhandene Werte in `WINEDLLOVERRIDES` gingen verloren.
- Versionen waren als Text statt als Zahl sortiert, langsame Downloads brachen ab, ersetzte Bibliotheken wurden mit falscher Version angezeigt.

- Startoptionen bewirkten mit manchen Proton-Versionen nichts oder waren unvollständig, darunter FPS-Limit, Gamescope, HDR und DLSS Unlocked. Die App nennt jetzt den Grund und was hilft.
- Der Direktstart verwendete nicht den Runner des Launchers.
- Meldungen der externen Prüfprogramme für TrueHDR und Video FG gingen verloren, wenn sie Probleme fanden.

**Offen**

- Beschädigte Sicherungsprotokolle sichtbar machen (in Arbeit).
- Profile umbenennen, löschen und exportieren. Sicherungen und Katalog aufräumen, beide wachsen bisher unbegrenzt.
- Die Seite „Sicherungen“ liest alle Einträge zu oft neu ein.
- Steam als Flatpak verwendet einen eigenen Datenordner. Dafür gibt es bisher nur einen Hinweis.

## Unlocks

Die Bibliothek `gpu-unlocker` im Ordner `crates/unlocker` erkennt je Karte, welche Freischaltungen möglich, angefordert oder gemeldet sind, und beschreibt Einrichtung, Prüfung und Rückweg. Andere Programme können sie einbinden. Die Seite „Unlocks“ zeigt Zustand, Hindernisse und den vollständigen Plan. Ohne Fenster geben `dlss-manager --json` und `dlss-manager --plan` dasselbe aus.

Kein Einrichtungsbefehl wurde bisher ausgeführt. Die Befehle stammen aus den Quellen der jeweiligen Projekte. Ob ein Unlock wirkt, zeigt erst eine Messung auf der Karte.

## Lokales Paket

`1.0.0-alpha.2` für Linux x86-64 wird mit Benutzerinstaller und separater SHA-256-Prüfsumme gebaut. `packaging/check-install.sh` prüft Installation, Update und Deinstallation in einem temporären Benutzerordner. Die Deinstallation behält Profile und Sicherungen. Sie löscht keine Daten, solange Spieldateien getauscht sind. Das Paket enthält keine NVIDIA-Dateien und keine Mods. Es wurde kein GitHub-Release erstellt.

Das Projekt steht seit dem 30. Dezember 2026 unter der MIT-Lizenz. Das Paket enthält `LICENSE` und die Lizenzhinweise der eingebundenen Pakete, Schriften und Daten.

## Bis zur Freigabe offen

- Der Standardablauf auf einem Linux-Rechner mit RTX-Karte und Offline-Spiel: installieren, unverändert starten, DLL wechseln, Version im DLSS-Indikator ablesen, Original wiederherstellen, erneut starten. Ohne diesen Nachweis bleibt es eine Vorabversion.
- Danach die Hardwarefälle der [Abnahmematrix](abnahme.md), besonders HDR am Monitor, Frame-Pacing, Reflex, Flatpak und externe Mod-Versionen.
- Benachrichtigungen, HiDPI-Bildschirme und X11 auf einem echten Desktop.
