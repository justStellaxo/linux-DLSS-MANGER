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
3. **DLL-Katalog** öffnen. Erst auf Anforderung lädt die App Release-Metadaten von GitHub und einzelne x86-64-Laufzeiten aus dem Release-Tag von NVIDIA/DLSS. Alte Tags enthalten teilweise nur SR. Langsame Verbindungen sind kein Problem. Die App zeigt den Fortschritt, und der Download lässt sich abbrechen. Von selbst endet er erst, wenn 30 Sekunden lang keine Daten ankommen. Lokale ZIP-Archive und DLLs werden ebenfalls akzeptiert. Nur Dateien aus vertrauenswürdiger Quelle verwenden. Der Manager prüft PE-Architektur, Exportnamen, Produktversion und SHA-256. Er verifiziert keine Authenticode-Signaturen.
4. Für jede gefundene Datei festlegen, welche Version das Profil verwendet. **Original des Spiels** steht für die Datei, die das Spiel selbst mitbringt. Auch die installierte Version lässt sich fixieren. Bei mehreren Kopien anhand des relativen Pfads entscheiden. Im Katalog wird nur ausgewählt, getauscht wird noch nichts. Die App kann eine fehlende Engine-Integration durch einen DLL-Wechsel nicht ergänzen. Native Linux-Bibliotheken mit der Endung `.so` werden im Inventar aufgeführt und bleiben unverändert.
5. **Profile** öffnen. Eine Vorlage oder ein vorhandenes Profil als Ausgangspunkt wählen, Einstellungen anpassen und einen Namen vergeben. Eine Vorlage setzt die DLL-Auswahl auf **Original des Spiels** zurück, deshalb zuerst die Vorlage und danach die Versionen im Katalog wählen. **Speichern** merkt sich das Profil. Spieldateien und aktives Profil bleiben dabei, wie sie sind.
6. Spiel beenden und **Aktivieren** wählen. Die App zeigt vorher, welche Dateien sie tauscht und was dem Start im Weg steht. Bei Dateiwechseln und externen Komponenten ist eine Bestätigung nötig. Danach ist das Profil samt passenden DLLs wirksam. Bei einem Wechsel des Spiels werden ungespeicherte Eingaben verworfen.

### Spielordner bestätigen

Lässt sich der Spielordner nicht sicher bestimmen, zeigt **Spiele** den vermuteten Ordner und fragt, ob er vollständig ist. Ohne Bestätigung sucht die App auch in den umgebenden Ordnern nach Anti-Cheat. Ein Fund bei einem Nachbarspiel kann dann den Wechsel sperren. Mit Bestätigung zählt nur noch der gezeigte Ordner. Funde darin sperren immer.

Die Bestätigung gilt für Dateiwechsel und Spielstart. Sie verfällt, wenn der Ordner ersetzt wird, wenn direkt darin Unterordner hinzukommen oder verschwinden oder wenn in der Umgebung ein neuer Fund auftaucht. Dann fragt die App erneut. Über **Bestätigung zurücknehmen** lässt sie sich jederzeit aufheben.

### Profile aus einem Unterordner übernehmen

Frühere Versionen haben bei manchen Launchern den Programmordner, zum Beispiel `bin/x64`, für das Spiel gehalten. Findet die App dort gespeicherte Profile, bietet sie unter **Spiele** die Übernahme an. Profile, aktives Profil und Messungen werden kopiert, die alten Dateien bleiben erhalten. Gleichnamige Profile bekommen den Unterordner als Zusatz. Sicherungen gelten ohne weiteres Zutun auch für den neuen Ordner. Ein Profilstarter mit der alten Kennung verwendet nach der Übernahme das neue aktive Profil.

## Profile aktivieren

Beim Aktivieren schreibt der Manager zuerst ein Protokoll und Sicherungen, tauscht dann jede Datei einzeln und prüft jeden Schritt. Bisher unbekannte Originale kommen in den lokalen Katalog. Erst wenn alle Dateien passen, gilt das Profil als aktiv. Scheitert ein Schritt, nimmt die App den Wechsel zurück und das bisherige Profil bleibt aktiv.

Dateien ohne festgelegte Version gehen auf das Original des Spiels zurück. Ein Profil ohne DLL-Auswahl stellt also alle vom Manager getauschten Dateien wieder her. Nach einem Spielupdate gilt die neue Datei als Original. Von Hand oder durch andere Programme getauschte Dateien kennt der Manager nicht und behandelt sie ebenfalls als Original. Eine Grenze bleibt: Bringt ein Spielupdate genau die Version mit, die gerade eingetauscht ist, sehen beide Fälle auf der Festplatte gleich aus. Der Manager hält dann die ältere Datei weiter für das Original. Im Zweifel die Spieldateien im Launcher prüfen lassen.

Die Aktivierung ist gesperrt bei laufendem Spiel, falls Dateien zu tauschen sind, bei einem unterbrochenen früheren Wechsel, bei fehlenden Versionen im Katalog, bei zu wenig freiem Speicher, bei Schutzmerkmalen und solange Steam für das Spiel ein Update vorgemerkt hat oder ausführt. Die Rückkehr zu den Originalen bleibt auch bei Schutzmerkmalen möglich. Fehlende Programme wie MangoHud oder Gamescope nennt die App als Hinweis, das Spiel startet dann ohne sie.

Während des Wechsels bleibt das Fenster offen. Wird es geschlossen, wartet es auf das Ende des Vorgangs. Jeder Wechsel legt eine eigene Sicherung an, der Datenordner wächst dadurch mit.

## Spielstart

Während eines laufenden Offline-Spiels kann **Spiele → Geladene Bibliotheken prüfen** die sichtbaren Dateizuordnungen unter `/proc` lesen. Es werden nur Prozesse des eigenen Benutzers mit einer eingebundenen Datei im gewählten Spielordner berücksichtigt. Die Anzeige nennt Bibliotheken und die Produktversion, solange auf der Festplatte noch dieselbe Datei liegt. Wurde sie seit dem Spielstart ersetzt, steht dort, dass die Version unbekannt ist. Ein Neustart des Spiels lädt die neue Datei. Ein eingebundenes Modul garantiert keine aktiven Effekte. Bei Containern oder eingeschränkten Rechten kann die Zuordnung fehlen.

Für Steam nach dem Aktivieren **Profilstarter kopieren** verwenden. Bei Steam unter *Eigenschaften → Allgemein → Startoptionen* eintragen. Bisherige Optionen vor dem Ersetzen sichern. Den Installationsort des Programms stabil halten. Der Starter prüft das aktive Profil und festgelegte Dateihashes. Er schreibt beim Spielstart keine DLLs. Vorhandene Einträge in `WINEDLLOVERRIDES`, etwa von anderen Mods, bleiben erhalten. Nur für dieselbe DLL gilt die Angabe des Profils.

### Wann das Spiel startet und wann nicht

Der Starter meldet Abweichungen als Desktop-Benachrichtigung, sofern `notify-send` oder `gdbus` vorhanden ist. Das letzte Ergebnis mit Uhrzeit steht unter **Profile**, Probleme zusätzlich in der **Übersicht**. Mods sind hier festgelegte DLL-Versionen, OptiScaler, DLSS Unlocked, dlssg-open, SM86, nv-vfg-vk, lsfg-vk und TrueHDR.

| Lage beim Start | Ergebnis |
|---|---|
| Alles passt | Start mit Profil |
| Gamescope, GameMode oder MangoHud fehlt | Start ohne dieses Programm, übriges Profil gilt |
| Kein Profil aktiv oder keine Profildatei vorhanden | Start ohne Profil |
| Aktives Profil nicht lesbar oder ungültig, keine festgelegten DLLs oder Mods erkennbar | Start ohne Profil |
| Aktives Profil nicht lesbar oder ungültig, mit festgelegten DLLs oder Proxy-Mod | angehalten |
| Profildatei beschädigt oder aus einer neueren Version | angehalten, festgelegte Dateien sind nicht prüfbar |
| Spielordner verschoben oder nicht vollständig prüfbar, Profil ohne festgelegte DLLs und ohne Proxy-Mod | Start ohne Profil |
| Spielordner verschoben oder nicht vollständig prüfbar, Profil mit festgelegten DLLs oder Proxy-Mod | angehalten |
| Anti-Cheat gefunden, Profil ohne Mods und keine getauschten Dateien | Start ohne Profil |
| Anti-Cheat gefunden, Profil mit Mods oder getauschte Dateien im Spiel | angehalten |
| Festgelegte DLL fehlt oder hat eine andere Version, etwa nach einem Spielupdate | angehalten, Profil neu aktivieren |
| Steam ändert gerade die Dateien des Spiels | angehalten |
| Steam hat ein Update nur vorgemerkt | Start mit Profil, festgelegte DLLs werden wie immer geprüft |
| DLL-Wechsel läuft gerade | wartet bis zu drei Sekunden, dann angehalten |
| Früherer DLL-Wechsel unterbrochen | angehalten, unter **Sicherungen** abschließen |
| Startoption unvollständig oder Spielprogramm nicht gefunden | angehalten |

**Startoptionen kopieren** erzeugt alternativ die momentane statische Befehlszeile. Sie enthält keinen Prüfmechanismus für die gespeicherten Dateien. Die App schreibt die Steam-Konfiguration nicht eigenständig um. Bei Steam als Flatpak liegt der Datenordner an anderer Stelle, der Starter findet dort keine Profile und meldet das. Außerdem muss die ausführbare Datei in der Sandbox sichtbar und lauffähig sein. Die statische Vorschau ist dort oft einfacher.

Andere Launcher benötigen die Werte in der eigenen Umgebung. Der Direktstart eines ausgewählten Programms verwendet für Windows-EXE-Dateien `umu-run`, sofern im Suchpfad vorhanden. Launcher-spezifische Anmeldungen, Argumente und Stores sind über den eigentlichen Launcher zu starten. Eigene Shellbefehle übernimmt die App beim Import alter JSON-Profile nicht.

## Profilregeln

- Jede Installation hat eigene benannte Profile. Die globale Vorgabe gilt für neue Installationen ohne gespeicherte Profile. Lokale Dateipfade bleiben auf das Spiel beschränkt.
- Dateien ohne festgelegte Version stehen auf **Original des Spiels**. Beim Aktivieren holt der Manager diese Originale zurück, falls er sie vorher getauscht hat.
- Profile speichern ihre Einstellungen mit Namen und einer Formatnummer. Profile aus 1.0.0-alpha.1 werden beim ersten Speichern umgestellt, die alte Datei bleibt mit der Endung `.alpha1.json` erhalten. Unbekannte Angaben, etwa aus einer neueren Version, schalten nur das betroffene Profil ab. Sein Inhalt bleibt in der Datei stehen.
- Mehrere Fenster überschreiben sich nicht gegenseitig. Wurde dasselbe Profil inzwischen woanders geändert, fragt die App durch eine Meldung nach und speichert erst beim zweiten Versuch.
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

**Als Entwurf laden** holt die gemessene Variante zurück. Die vorgemerkten Dateien im Katalog prüfen. Danach das Profil aktivieren. Der Tensorvergleich berechnet die relative Änderung zweier extern gemessener Durchsätze. Die App misst keine Eingabelatenz und startet keinen CUDA-Benchmark.

## Sicherungen und Daten

Unter `${XDG_DATA_HOME:-~/.local/share}/dlss-manager/` liegen Katalog, Ordnerliste, Profile, Messdaten, Sicherungen und der letzte Startbericht je Spiel. Diese Daten gehören zum Benutzer. Sicherungen können proprietäre Originaldateien enthalten. Nicht weitergeben oder ins Repository einchecken.

Für die Rückkehr zum Original genügt es meist, ein Profil ohne DLL-Auswahl zu aktivieren. Einzelne Wechsel lassen sich unter **Sicherungen** zurücknehmen. Bei mehreren Wechseln derselben Datei zuerst die jüngste Sicherung wiederherstellen. Die App nennt sie, falls eine ältere gewählt wurde.

Nach einem Abbruch **Sicherungen** öffnen. Ein unterbrochener Vorgang ist gelb markiert und hält den Spielstart an. Zwei Wege führen heraus:

- **Wiederherstellen** entscheidet pro Datei. Dateien mit der gewechselten Version gehen auf den vorherigen Stand zurück. Dateien, die ein Spielupdate oder ein anderes Programm inzwischen geändert hat, bleiben unverändert und werden genannt. Dasselbe gilt für fehlende Dateien. Während Steam die Dateien des Spiels ändert, wartet die Wiederherstellung. Ein nur vorgemerktes Update stört sie nicht.
- **Aktuellen Stand übernehmen** ändert keine Spieldatei und schließt den Vorgang ab. Das hilft auch, wenn das Spiel deinstalliert wurde. Ist nur ein Laufwerk nicht eingehängt, zuerst das Laufwerk einhängen. Die gesicherten Dateien bleiben im Datenordner.

Steht ein Vorgang auf „Durch spätere Wechsel erledigt“, ist die Datei danach zum Original zurückgekehrt oder durch ein Spielupdate ersetzt worden. Er lässt sich nicht mehr zurücknehmen, damit keine neuere Spieldatei überschrieben wird. Steht ein Vorgang auf „Vorbereitung“, endete er vor dem ersten Wechsel. Die Spieldateien sind dann unverändert, es ist nichts zu tun.

Vor einer Deinstallation zuerst die gewünschten Originale wiederherstellen und den Profilstarter aus den Steam-Optionen entfernen. Dann die Binärdatei `~/.local/bin/dlss-manager` entfernen, außerdem unter dem Benutzer-Datenverzeichnis den Menüeintrag `applications/dlss-manager.desktop`, das Symbol `icons/hicolor/scalable/apps/dlss-manager.svg` und den Ordner `doc/dlss-manager/` mit den Lizenztexten. Die Sicherungen gesondert aufbewahren.
