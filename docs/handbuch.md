# Handbuch · DLSS Manager für Linux

## Installation

Die Vorabversion richtet sich an Linux x86-64 mit Vulkan und Wayland oder X11. Der Dateidialog verwendet den Desktop-Dateiauswahldienst. Steam, Proton, MangoHud, Gamescope und die externen Grafik-Layer sind optionale, eigenständige Installationen. Die App braucht keine Root-Rechte.

Im Quellbaum startet `cargo run --locked` das Entwicklungsprogramm. Für den optimierten Build mit lokalem Paket unter `dist/` dient `./packaging/package.sh`. Ein vorhandenes Archiv zusammen mit der Prüfsummendatei im gleichen Ordner prüfen, entpacken und den Installer im entpackten Ordner ausführen.

```sh
sha256sum -c dlss-manager-1.0.0-alpha.1-linux-x86_64.tar.gz.sha256
tar -xzf dlss-manager-1.0.0-alpha.1-linux-x86_64.tar.gz
cd dlss-manager-1.0.0-alpha.1-linux-x86_64
./install.sh
```

Der Installer legt die Anwendung unter `~/.local/bin/dlss-manager` ab und erstellt einen Menüeintrag. Die Lizenz und die Hinweise zu den eingebundenen Paketen liegen danach unter `~/.local/share/doc/dlss-manager/`, bei gesetztem `XDG_DATA_HOME` unter `doc/dlss-manager/` in diesem Ordner. Ein erneuter Aufruf aktualisiert das Programm. Die Binärdatei ist für die Linux-Systembibliotheken des Build-Rechners erstellt. Bei einer älteren glibc lokal aus dem Quellcode bauen.

## Erste Schritte

1. **Spiele** öffnen und das Spiel auswählen. Steam wird über die Bibliotheken und App-Manifeste gelesen. Dazu kommen Spiele, die in Steam von Hand hinzugefügt wurden. Proton, Steam Linux Runtime und andere Werkzeuge erscheinen nicht in der Liste. Für Heroic, Faugus, Bottles, Lutris und lokale Desktop-Einträge liest die App unterstützte JSON-, YAML- oder Desktop-Dateien. Befehle daraus führt sie nie aus. Fehlt ein Titel, über **Ordner** das vollständige Spielverzeichnis hinzufügen. Nennt ein Launcher nur das Programm, zum Beispiel in `bin/x64`, sucht die App den Spielordner darüber. Lässt er sich nicht sicher bestimmen, durchsucht sie auch die umgebenden Ordner, aber nie über den Bibliotheksordner, das Benutzerverzeichnis, das Laufwerk oder `Program Files` hinaus.
2. **System** zeigt Kernelmodule, PCI-Bindung, NVIDIA- und Vulkan-Angaben, Layer-Manifeste und Programme. Fehlende Informationen bleiben offen. Für die Textansicht dient `dlss-manager --diagnose`. Der Bericht wird lokal erstellt und kann Geräte- und Treiberdaten enthalten.
3. **DLL-Katalog** öffnen. Erst auf Anforderung lädt die App Release-Metadaten von GitHub und einzelne x86-64-Laufzeiten aus dem Release-Tag von NVIDIA/DLSS. Alte Tags enthalten teilweise nur SR. Langsame Verbindungen sind kein Problem. Der Download endet erst, wenn 30 Sekunden lang keine Daten ankommen. Lokale ZIP-Archive und DLLs werden ebenfalls akzeptiert. Nur Dateien aus vertrauenswürdiger Quelle verwenden. Der Manager prüft PE-Architektur, Exportnamen, Produktversion und SHA-256. Er verifiziert keine Authenticode-Signaturen.
4. Eine Datei pro vorhandenem Ziel auswählen. Auch die installierte Version lässt sich für ein Profil fixieren. Bei mehreren Kopien anhand des relativen Pfads entscheiden. Die App kann eine fehlende Engine-Integration durch einen DLL-Wechsel nicht ergänzen. Native Linux-Bibliotheken mit der Endung `.so` werden im Inventar aufgeführt und bleiben unverändert.
5. Spiel beenden, Offline-Titel und Quelle prüfen, dann **Dateien sichern und wechseln**. Der Manager schreibt zunächst Sicherungen, nimmt bisher unbekannte Originale in den lokalen Katalog auf und prüft bei jedem Schritt den Dateistand. Der Wechsel wird pro Datei atomar durchgeführt. Für die Gruppe gibt es ein Wiederherstellungsjournal.
6. **Profile** öffnen. Erst eine Vorlage wählen, danach die zugehörigen DLLs im Katalog festlegen. Unter einem eigenen Namen speichern. Der Entwurf im Fenster ist erst nach **Speichern und aktivieren** für den Starter wirksam. Bei einem Wechsel des Spiels werden ungespeicherte Eingaben verworfen.

## Spielstart

Während eines laufenden Offline-Spiels kann **Spiele → Geladene Bibliotheken prüfen** die sichtbaren Dateizuordnungen unter `/proc` lesen. Es werden nur Prozesse des eigenen Benutzers mit einer eingebundenen Datei im gewählten Spielordner berücksichtigt. Die Anzeige nennt Bibliotheken und die Produktversion, solange auf der Festplatte noch dieselbe Datei liegt. Wurde sie seit dem Spielstart ersetzt, steht dort, dass die Version unbekannt ist. Ein Neustart des Spiels lädt die neue Datei. Ein eingebundenes Modul garantiert keine aktiven Effekte. Bei Containern oder eingeschränkten Rechten kann die Zuordnung fehlen.

Für Steam nach dem Speichern **Profilstarter kopieren** verwenden. Bei Steam unter *Eigenschaften → Allgemein → Startoptionen* eintragen. Bisherige Optionen vor dem Ersetzen sichern. Den Installationsort des Programms stabil halten. Der Starter prüft das aktive Profil und festgelegte Dateihashes. Nach einem Spielupdate oder bei ausstehenden Dateiwechseln zuerst den Katalog oder die Sicherungen prüfen. Er schreibt beim Spielstart keine DLLs.

**Startoptionen kopieren** erzeugt alternativ die momentane statische Befehlszeile. Sie enthält keinen Prüfmechanismus für die gespeicherten Dateien. Die App schreibt die Steam-Konfiguration nicht eigenständig um. Bei Steam als Flatpak muss die ausführbare Datei in der Sandbox sichtbar und lauffähig sein. Die statische Vorschau ist dort oft einfacher.

Andere Launcher benötigen die Werte in der eigenen Umgebung. Der Direktstart eines ausgewählten Programms verwendet für Windows-EXE-Dateien `umu-run`, sofern im Suchpfad vorhanden. Launcher-spezifische Anmeldungen, Argumente und Stores sind über den eigentlichen Launcher zu starten. Eigene Shellbefehle übernimmt die App beim Import alter JSON-Profile nicht.

## Profilregeln

- Jede Installation hat eigene benannte Profile. Die globale Vorgabe gilt für neue Installationen ohne gespeicherte Profile. Lokale Dateipfade bleiben auf das Spiel beschränkt.
- Spielstandard lässt die momentan im Ordner liegenden Dateien in Ruhe. Zum Zurücksetzen gewechselter DLLs die Sicherungen verwenden. Eine Profilvorlage allein stellt keine Originale wieder her.
- Für lokale DLL-Pins die Quelle **Lokale Spieldateien** wählen. GE/CachyOS-Upgrade und NGX-Updater sind alternative Quellen. Die verfügbaren Optionen hängen von der installierten Proton-Version ab.
- Modus, SR- und RR-Modell sind getrennt. Auf RTX 20 und 30 mit K beginnen. Für die Wirksamkeitskontrolle den DLSS-Indikator im Spiel prüfen. Ein gesetzter Wert in der Startvorschau dokumentiert die Anforderung.
- Nur einen Erzeuger für Zwischenbilder verwenden. Bei externen Verfahren das integrierte FG deaktivieren. DLSS FG benötigt passende Spielunterstützung, Smooth Motion oder VFG arbeiten auf dem fertigen Bild. DLSS Unlocked, OptiScaler, dlssg-open, SM86 und lsfg-vk erfordern eine passende externe Installation. Für Proxy-Mods den tatsächlich installierten Dateinamen wählen. Den internen Mod-Modus im zugehörigen Menü einstellen.
- TrueHDR ist für SDR-Inhalte bestimmt. HDR-Ausgabe im Desktop oder in Gamescope aktivieren. VFG plus HDR verwendet eine definierte Reihenfolge. Die externen Tests `nvhdr doctor` und `nvvfg doctor` lassen sich unter **System** gezielt aufrufen. Der VFG-Test kann GPU-Arbeit auslösen.
- Keine Mods oder DLL-Wechsel bei geschützten Spielen. Die Suche nach Anti-Cheat-Dateien und die Prüfung laufender Prozesse sind unvollständig, insbesondere bei getrennten Prefixes und Sandboxes. Fehlende Treffer sind keine Freigabe.
- Ein Spiel gilt als geschützt, wenn bekannte Dateien oder Ordner eines Anti-Cheats gefunden werden oder das Steam-Spiel in der eingebauten Liste von [AreWeAntiCheatYet](https://github.com/AreWeAntiCheatYet/AreWeAntiCheatYet) mit einem Anti-Cheat steht. Die Liste ist eine Momentaufnahme und unvollständig. VAC und FairFight prüfen anders und führen nur zu einem Hinweis. Auch dort keine veränderten Dateien online verwenden.
- Als unvollständig gilt die Suche bei nicht lesbaren Ordnern, bei Verknüpfungen auf Ordner außerhalb des Spiels, bei verknüpften DLSS-Dateien und ab 500.000 Einträgen. Dann bleiben Dateiwechsel gesperrt.
- Treiber- und Tensor-Unlocks werden lesend erfasst. Der Manager installiert weder Treiber noch Firmware und ändert keine Kernelparameter. Ein Kernelhinweis zum letzten Start oder Resume ist kein Leistungsnachweis.

## Messungen

MangoHud für das Spiel aktivieren. Für die Vergleichsmessung in MangoHud `log_interval=0` für einzelne Frames einstellen und eine Rohdaten-CSV mit der Spalte `frametime` in Millisekunden aufnehmen. Das Spiel vor jeder Messung aufwärmen. Aufnahme nach dem Aufwärmen beginnen. Die Zusammenfassung von MangoHud enthält keine vollständige Zeitreihe.

Unter **Messungen** Szene und Auflösung eintragen. Den Messpunkt nur dann als gerendert oder ausgegeben markieren, wenn die Reihenfolge der Layer bekannt ist. Pro Profil mindestens drei unabhängige Durchläufe samt Stabilität und Bildfehlern dokumentieren. Jede CSV muss mindestens 100 gültige Stichproben enthalten. Die App erkennt Duplikate am Dateiinhalt und speichert Kennzahlen mit dem aktuellen Profil und den vorgefundenen Dateiversionen. Sie kann die tatsächlich während eines früheren Laufs benutzte DLL nicht aus der CSV rekonstruieren.

Die FPS je Lauf ergeben sich aus der mittleren Frametime. Das 1%-Low verwendet die mittlere Dauer der langsamsten 1 % aller erfassten Frames. p99 benennt die 99. Perzentile der Framezeiten. Die Empfehlung setzt mindestens zwei stabile Gruppen mit je drei Läufen, einen bekannten Messpunkt, getrennte FPS-Bereiche und vergleichbare 1%-Lows voraus. Geänderte erkannte Treiber, Spielbuilds und Runner werden getrennt ausgewertet. Fehlende Versionsinformationen bei manuellen Installationen im Szenarionamen ergänzen.

**Als Entwurf laden** holt die gemessene Variante zurück. Die vorgemerkten Dateien im Katalog prüfen und anwenden. Danach das Profil speichern. Der Tensorvergleich berechnet die relative Änderung zweier extern gemessener Durchsätze. Die App misst keine Eingabelatenz und startet keinen CUDA-Benchmark.

## Sicherungen und Daten

Unter `${XDG_DATA_HOME:-~/.local/share}/dlss-manager/` liegen Katalog, Ordnerliste, Profile, Messdaten und Sicherungen. Diese Daten gehören zum Benutzer. Sicherungen können proprietäre Originaldateien enthalten. Nicht weitergeben oder ins Repository einchecken.

Nach einem Abbruch **Sicherungen** öffnen und die jüngste offene Gruppe prüfen. Bei mehreren Wechseln in umgekehrter Reihenfolge zurückgehen. Bei abweichendem Hash nach einem Spielupdate verweigert die App das Überschreiben. Dann den aktuellen Stand mit dem Launcher reparieren oder neu prüfen und die Profilbindung aktualisieren.

Vor einer Deinstallation zuerst die gewünschten Originale wiederherstellen und den Profilstarter aus den Steam-Optionen entfernen. Dann die Binärdatei `~/.local/bin/dlss-manager` entfernen, außerdem unter dem Benutzer-Datenverzeichnis den Menüeintrag `applications/dlss-manager.desktop`, das Symbol `icons/hicolor/scalable/apps/dlss-manager.svg` und den Ordner `doc/dlss-manager/` mit den Lizenztexten. Die Sicherungen gesondert aufbewahren.
