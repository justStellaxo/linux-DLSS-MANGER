# Entwicklungsstand · 30. Dezember 2026

Geprüft wurde bisher ausschließlich mit nachgebauten Spielordnern, Launcher-Dateien, Rechnern und Protokollen sowie mit Kopien echter NVIDIA-DLLs. Steam, Proton, externe Layer und RTX-Karten waren an keinem Test beteiligt.

| Paket | Stand | Nachweis und nächster Schritt |
|---|---|---|
| A | Abgeschlossen | Native Oberfläche, Datenordner, Seitennavigation. Alle acht Seiten in echten Fensterbildern durchgesehen, siehe [Fenstertest](#fenstertest). |
| B | Umgesetzt | Steam mit weiteren Bibliotheken und von Hand hinzugefügten Spielen, Heroic, Lutris, Bottles, Faugus und Desktop-Einträge. Spielordner und Runner werden erkannt, Steam auch als Flatpak. Treiber, Karten und Freischaltungen erkennt die Bibliothek `gpu-unlocker`, auch bei mehreren Karten. |
| C | Umgesetzt | Tausch mit Journal, Sicherung und Prüfung vor und nach jedem Schreibvorgang. Wiederherstellung pro Datei. Prüfung der NVIDIA-Signatur, Wechsel von Streamline als Satz, Bibliotheken für native Linux-Spiele. Katalog und Sicherungen lassen sich aufräumen. Tausch von Kopien echter NVIDIA-DLLs bestanden, keine DLL ausgeführt. |
| D | Umgesetzt | Aktivieren wechselt DLLs und Profil in einem Schritt. Profile lassen sich umbenennen, löschen und exportieren. Der Starter meldet jedes Problem sichtbar. Startoptionen richten sich nach der Proton- oder Wine-Version, die das Spiel startet. Die Versionsgrenzen stammen aus den Quellen der Projekte, eine Wirkung im Spiel ist nicht geprüft. |
| E | Umgesetzt | MangoHud-Import und Vergleich stabiler Messreihen mit synthetischen Daten. „Letzter Lauf“ wertet die Protokolle eines Spielstarts aus, geprüft mit nachgebauten Protokollen. |
| F | In Arbeit | Paket, Installation, Update und Deinstallation geprüft. Lizenzhinweise vollständig. Die [Testanleitung](testanleitung.md) für den Hardwaretest liegt bei. Es fehlt die Prüfung mit einem echten Proton-Spiel auf einer RTX-Karte. |
| G | Offen | Wartet auf den Hardwarenachweis. |

## Was dazugekommen ist

Alles hier ist nur mit nachgebauten Daten geprüft, sofern nichts anderes dabeisteht.

- **Signatur:** Die App rechnet NVIDIAs Unterschrift bei Windows-DLLs nach, beim Import und direkt vor dem Einsetzen. Veränderte Dateien lehnt sie ab, unsignierte und fremde nur nach Freigabe. Ob ein Zertifikat widerrufen wurde, prüft sie nicht.
- **Streamline:** Die `sl.*.dll` eines Ordners wechseln gemeinsam. Unpassende Hauptversionen, unvollständige Sätze und ältere Versionen lehnt die App ab. Ob ein Spiel mit einer anderen Version startet, zeigt erst das Spiel.
- **Native Linux-Spiele:** Die neuere Bibliothek kommt neben die alte, wie NVIDIA es beschreibt. Für diese Dateien gibt es keine öffentliche Signaturprüfung, deshalb ist immer eine Freigabe nötig.
- **Letzter Lauf:** Die Spielseite zeigt je Einstellung, ob ein Protokoll sie bestätigt, ihr widerspricht oder nichts dazu sagt.
- **Aufräumen:** Sicherungen und Katalogversionen lassen sich entfernen, sobald kein Rückweg und kein Profil sie mehr braucht. Unlesbare Protokolle werden sichtbar und halten das Betroffene fest.
- **Profilverwaltung:** Umbenennen, Löschen, Exportieren und Importieren. Löschen holt beim aktiven Profil zuerst die Originale zurück. Vor dem Verlust nicht gespeicherter Eingaben fragt die App.
- **Steam als Flatpak:** Die App erkennt es, zeigt fehlende Freigaben und den Befehl dazu und ändert selbst keine Rechte. Mit einem echten Steam als Flatpak ist das nicht erprobt. Andere Launcher als Flatpak werden nicht unterstützt.

## Tests

Auf dem aktuellen Stand laufen 298 Tests der App und 59 der Bibliothek `gpu-unlocker`, alle erfolgreich. Clippy und Formatierung sind fehlerfrei. Der Tausch mit echten NVIDIA-DLLs und der Abruf aus dem Live-Katalog laufen als gesonderte Prüfungen. Die Testreihe lief auch auf einem GitHub-Rechner durch, zuletzt mit einem Stand vom selben Tag.

## Fenstertest

Am 30. Dezember 2026 wurden alle acht Seiten in echten Fensterbildern geprüft, mit Weston und Vulkan über Lavapipe, 1200 und 850 Pixel breit. Es gab drei Fälle: allererster Start ohne Spiele, gefundene Spiele ohne gespeicherte Daten und ein gut gefülltes Beispiel. Grafikkarte, Treiber, Spiele und Protokolle waren nachgebaut. Danach nennen leere Seiten den nächsten Schritt, gleiche Knöpfe heißen überall gleich, Zahlen und Zeiten haben dieselbe Schreibweise, und Textfelder und Kästchen sind besser zu erkennen.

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

Auch die damals offenen Punkte sind umgesetzt: beschädigte Sicherungsprotokolle werden sichtbar, Profile und Sicherungen lassen sich verwalten, die Seite „Sicherungen“ liest nicht mehr ständig alles neu, und Steam als Flatpak hat einen eigenen Ablauf.

## Unabhängige Prüfung vor dem Hardwaretest

Eine zweite, unabhängige Prüfung am 30. Dezember fand sieben Fehler, darunter Wege, auf denen die App eine getauschte Datei für das Original hielt. Alle sieben sind behoben und mit Tests abgesichert, auch hier nur mit nachgebauten Spielen.

- **Verschobene Spiele:** Die App erkennt sie am neuen Ort an ihren getauschten Dateien, fragt nach und überträgt Wechsel und Profile. Bis dahin bleiben Sicherungen und Originale erhalten.
- **Verknüpfte Spielordner:** Steam-Spiele werden auch hinter Verknüpfungen und bei Steam als Flatpak erkannt. Fehlt die Steam-Datei zum Spiel, sperrt die App den Wechsel und nennt den Grund.
- **Start ohne Profil:** Der Starter prüft Anti-Cheat, laufende Updates und getauschte Dateien jetzt auch ohne aktives Profil.
- **Spielupdates:** Hat Steam das Spiel seit dem Wechsel aktualisiert, fragt die App vor dem Zurückholen des Originals. Bei Sicherungen aus älteren Versionen der App fehlt die Angabe dafür, dort fragt sie nicht.
- **Uhrzeit:** Die Reihenfolge der Wechsel hängt nicht mehr von der Uhr ab.
- **Unlesbare Dateien:** Eine getauschte Datei, die sich nicht lesen lässt, gilt nicht mehr als Original.
- **Beschädigte DLLs:** Sie werden abgelehnt, statt die App zu beenden.

## Unlocks

Die Bibliothek `gpu-unlocker` im Ordner `crates/unlocker` erkennt je Karte, welche Freischaltungen möglich, angefordert oder gemeldet sind, und beschreibt Einrichtung, Prüfung und Rückweg. Andere Programme können sie einbinden. Die Seite „Unlocks“ zeigt Zustand, Hindernisse und den vollständigen Plan. Ohne Fenster geben `dlss-manager --json` und `dlss-manager --plan` dasselbe aus.

Installiert und auf einer Karte ausprobiert wurde bisher nichts. Die Befehle stammen aus den Quellen der jeweiligen Projekte. Ein Probebau unter Ubuntu 26.04 mit Kernel 7.0 ergab am 30. Dezember 2026:

- **gpu-unlock:** Download, Prüfsummen, Paketbau und Modul funktionieren mit den Befehlen aus dem Plan.
- **turing-unlock:** Der Bau scheitert, weil eine festgelegte Datei nicht mehr im Archiv von CachyOS liegt. Der Plan warnt davor.
- **P2P-Module:** Alle fünf Kernelmodule für Treiber 620.85.02 lassen sich bauen. Der Patch für CUDA ist nur gelesen.

Für Fedora und Arch sind die Befehle weiterhin nur gelesen. Ob ein Unlock wirkt, zeigt erst eine Messung auf der Karte.

## Paket

`1.0.0-alpha.4` für Linux x86-64 besteht aus einem Archiv mit Benutzerinstaller und einer SHA-256-Prüfsumme. Es wird in einer alten Umgebung gebaut (manylinux_2_28), damit es auch auf älteren Systemen startet. Das Programm verlangt glibc 2.28. `packaging/check-glibc.sh` misst das bei jedem Bau und bricht oberhalb von 2.28 ab.

`packaging/check-install.sh` prüft Installation, Update und Deinstallation in einem temporären Benutzerordner. Die Deinstallation behält Profile und Sicherungen. Sie löscht keine Daten, solange Spieldateien getauscht sind. Das Paket enthält keine NVIDIA-Dateien und keine Mods. Es wurde kein GitHub-Release erstellt.

Der von Hand startbare GitHub-Ablauf „Package“ baut und prüft dieses Paket. Das Ergebnis liegt sieben Tage beim jeweiligen Lauf.

Das Projekt steht seit dem 30. Dezember 2026 unter der MIT-Lizenz. Das Paket enthält `LICENSE` und die Lizenzhinweise der eingebundenen Pakete, Schriften und Daten.

## Bis zur Freigabe offen

- Der Standardablauf auf einem Linux-Rechner mit RTX-Karte und Offline-Spiel: installieren, unverändert starten, DLL wechseln, Version in der DLSS-Anzeige ablesen, Original wiederherstellen, erneut starten. Die [Testanleitung](testanleitung.md) führt hindurch. Ohne diesen Nachweis bleibt es eine Vorabversion.
- Danach die Hardwarefälle der [Abnahmematrix](abnahme.md), besonders HDR am Monitor, Frame-Pacing, Reflex, Flatpak und externe Mod-Versionen.
- Benachrichtigungen, HiDPI-Bildschirme und X11 auf einem echten Desktop.
