# Handbuch · DLSS Manager für Linux

## Installation

Die Vorabversion läuft auf Linux x86-64 mit Vulkan, Wayland oder X11 und glibc 2.28 oder neuer. Das erfüllen zum Beispiel Debian ab 10, Ubuntu ab 18.10, Fedora ab 29 und RHEL ab 8. `ldd --version` nennt die eigene Version. NixOS und Alpine führen das Programm nicht ohne Weiteres aus. Der Dateidialog verwendet den Desktop-Dateiauswahldienst. Steam, Proton, MangoHud, Gamescope und die externen Grafik-Layer sind optionale, eigenständige Installationen. Die App braucht keine Root-Rechte.

Im Quellbaum startet `cargo run --locked` das Entwicklungsprogramm. `./packaging/package.sh --local` baut ein Paket unter `dist/`, das nur für den eigenen Rechner gedacht ist. Ohne `--local` bricht der Bau ab, wenn das Programm eine neuere glibc als 2.28 verlangt. Pakete zum Weitergeben entstehen deshalb in einer alten Umgebung, mit dem von Hand startbaren GitHub-Ablauf „Package“. Ein vorhandenes Archiv zusammen mit der Prüfsummendatei im gleichen Ordner prüfen, entpacken und den Installer im entpackten Ordner ausführen.

```sh
sha256sum -c dlss-manager-1.0.0-alpha.4-linux-x86_64.tar.gz.sha256
tar -xzf dlss-manager-1.0.0-alpha.4-linux-x86_64.tar.gz
cd dlss-manager-1.0.0-alpha.4-linux-x86_64
./install.sh
```

Der Installer legt die Anwendung unter `~/.local/bin/dlss-manager` ab und erstellt einen Menüeintrag. Die Lizenz und die Hinweise zu den eingebundenen Paketen liegen danach unter `~/.local/share/doc/dlss-manager/`, bei gesetztem `XDG_DATA_HOME` unter `doc/dlss-manager/` in diesem Ordner. Ein erneuter Aufruf aktualisiert das Programm, Profile und Sicherungen bleiben erhalten. Läuft DLSS Manager dabei noch, arbeitet das offene Fenster bis zum Neustart mit der alten Version weiter. Der Installer sagt das und meldet auch, wenn `~/.local/bin` nicht im Suchpfad (`PATH`) steht. Der Menüeintrag funktioniert dann trotzdem. Fehlen Schreibrechte in einem der Ordner, bricht er vor der ersten Änderung ab. Mit `sudo` oder als root startet er nicht. Startet das Programm auf dem System nicht, etwa wegen einer zu alten glibc, sagt er das ebenfalls vorher.

## Deinstallation

Vor dem Entfernen drei Dinge erledigen, solange das Programm noch da ist:

1. **Profilstarter aus Steam löschen.** Steht der Starter in den Startoptionen eines Spiels, startet das Spiel ohne DLSS Manager nicht mehr. Den Eintrag in Steam unter *Eigenschaften → Allgemein → Startoptionen* entfernen. Welche Spiele betroffen sind, zeigt `dlss-manager --starters`. Bei Steam als Flatpak danach auch die Freigaben zurücknehmen, der Befehl steht in derselben Ausgabe.
2. **Originale zurückholen.** Getauschte DLLs bleiben sonst im Spiel. Unter **Sicherungen** die Wechsel wiederherstellen. Welche Dateien noch getauscht sind, zeigt `dlss-manager --swapped`.
3. **Unlocks zurücknehmen**, falls eingerichtet. Module im System entfernt die Deinstallation nicht. Der Weg steht auf der Seite [Unlocks](#unlocks).

Dann das mitinstallierte Skript starten. Es braucht das Archiv nicht mehr.

```sh
~/.local/bin/dlss-manager-uninstall
```

Das Skript nennt zuerst die Spiele mit Profilstarter und fragt dann nach. Es liest dafür Steams Dateien `localconfig.vdf` und `shortcuts.vdf` und ändert sie nicht. Läuft Steam gerade, kann die Liste veraltet sein. Spiele mit gespeichertem Profil, bei denen kein Starter gefunden wurde, stehen gesondert darunter. Solange DLSS Manager läuft, wird nichts entfernt.

Entfernt werden das Programm, der Menüeintrag, das Symbol, die beiden Lizenzdateien und das Skript selbst. Liegt einer dieser Ordner hinter einer Verknüpfung an einem anderen Ort, bleibt die Datei dort und das Skript nennt sie. War `XDG_DATA_HOME` bei der Installation gesetzt, muss es hier genauso gesetzt sein.

Deine Daten bleiben erhalten. Das Skript nennt den Ordner, siehe [Sicherungen und Daten](#sicherungen-und-daten).

| Option | Wirkung |
|---|---|
| `--yes` | Entfernt ohne Rückfrage. Die eigenen Daten bleiben. |
| `--delete-data` | Löscht zusätzlich den ganzen Datenordner mit Profilen, Sicherungen, Katalog, Messungen und Unlock-Skripten. Dafür musst du immer `LOESCHEN` eintippen. |

`--delete-data` lehnt ab, solange eine Sicherung noch gebraucht wird oder ihr Protokoll nicht lesbar ist. Ohne die Sicherungen gäbe es keinen Weg zurück zu den Originalen. Das gilt auch, wenn das Laufwerk mit dem Spiel gerade nicht eingehängt ist. Ebenso bleibt alles erhalten, solange die Ordnerliste oder eine Profildatei beschädigt ist, denn dann kann die Liste der Spiele unvollständig sein. Eine solche Datei zuerst in der App beiseitelegen. Ist das Spiel deinstalliert, unter **Sicherungen** den Vorgang mit **Aktuellen Stand übernehmen** abschließen. Wer die Daten erst später löschen will, startet `./uninstall.sh --delete-data` aus dem entpackten Archiv.

`dlss-manager --swapped` und `--starters` lesen nur. `--swapped` endet mit Code 0, wenn keine Dateien getauscht sind, mit Code 3, wenn doch, und mit Code 1, wenn sich das nicht klären lässt. `--starters` endet mit Code 4, wenn eine beschädigte Datei des DLSS Managers die Liste unvollständig machen kann.

## Erste Schritte

1. **Spiele** öffnen und das Spiel auswählen. Steam wird über die Bibliotheken und App-Manifeste gelesen. Dazu kommen Spiele, die in Steam von Hand hinzugefügt wurden. Proton, Steam Linux Runtime und andere Werkzeuge erscheinen nicht in der Liste. Für Heroic, Faugus, Bottles, Lutris und lokale Desktop-Einträge liest die App unterstützte JSON-, YAML- oder Desktop-Dateien. Befehle daraus führt sie nie aus. Fehlt ein Titel, über **+ Spielordner** das vollständige Spielverzeichnis hinzufügen. Nennt ein Launcher nur das Programm, zum Beispiel in `bin/x64`, sucht die App den Spielordner darüber. Lässt er sich nicht sicher bestimmen, durchsucht sie auch die umgebenden Ordner, aber nie über den Bibliotheksordner, das Benutzerverzeichnis, das Laufwerk oder `Program Files` hinaus.
2. **System** zeigt Kernelmodule, PCI-Bindung, NVIDIA- und Vulkan-Angaben, Layer-Manifeste und Programme. Fehlende Informationen bleiben offen. Freischaltungen für NVIDIA-Karten stehen daneben unter **Unlocks**. Die Empfehlungen richten sich nach dem Chip jeder erkannten Karte. Für die Textansicht dient `dlss-manager --diagnose`. Der Bericht wird lokal erstellt und kann Geräte- und Treiberdaten enthalten.
3. **DLL-Katalog** öffnen. Erst auf Anforderung lädt die App Release-Metadaten von GitHub und einzelne x86-64-Laufzeiten aus dem Release-Tag von NVIDIA/DLSS. Alte Tags enthalten teilweise nur SR. Langsame Verbindungen sind kein Problem. Die App zeigt den Fortschritt, und der Download lässt sich abbrechen. Von selbst endet er erst, wenn 30 Sekunden lang keine Daten ankommen. Lokale ZIP-Archive und einzelne Dateien werden ebenfalls akzeptiert. Der Manager prüft Architektur, internen Namen, Version, SHA-256 und bei Windows-DLLs die Signatur. Mehr dazu unter [Herkunft und Signatur](#herkunft-und-signatur).
4. Für jede gefundene Datei festlegen, welche Version das Profil verwendet. **Original des Spiels** steht für die Datei, die das Spiel selbst mitbringt. Auch die installierte Version lässt sich fixieren. Bei mehreren Kopien anhand des relativen Pfads entscheiden. Im Katalog wird nur ausgewählt, getauscht wird noch nichts. Die App kann eine fehlende Engine-Integration durch einen DLL-Wechsel nicht ergänzen. Für Streamline und für native Linux-Spiele gelten eigene Regeln, siehe [Streamline](#streamline) und [Native Linux-Spiele](#native-linux-spiele).
5. **Profile** öffnen. Eine Vorlage oder ein vorhandenes Profil als Ausgangspunkt wählen, Einstellungen anpassen und einen Namen vergeben. Eine Vorlage setzt die DLL-Auswahl auf **Original des Spiels** zurück, deshalb zuerst die Vorlage und danach die Versionen im Katalog wählen. **Speichern** merkt sich das Profil. Spieldateien und aktives Profil bleiben dabei, wie sie sind.
6. Spiel beenden und **Aktivieren** wählen. Die App zeigt vorher, welche Dateien sie tauscht und was dem Start im Weg steht. Bei Dateiwechseln und externen Komponenten ist eine Bestätigung nötig. Danach ist das Profil samt passenden DLLs wirksam. Bevor nicht gespeicherte Eingaben verloren gehen, fragt die App nach.

### Herkunft und Signatur

Windows-DLLs von NVIDIA tragen eine digitale Unterschrift. Die App rechnet sie bei jeder Datei nach, die in den Katalog kommt, und noch einmal direkt vor dem Einsetzen. Das Ergebnis steht im Katalog und bei den installierten DLSS-Dateien.

| Anzeige | Bedeutung | Einsetzen |
|---|---|---|
| Von NVIDIA signiert, unverändert | Inhalt, Unterschrift und Zertifikat passen zusammen, das Zertifikat ist auf NVIDIA Corporation ausgestellt | ja |
| Signatur beschädigt | Die Datei wurde nach dem Signieren verändert, oder das Zertifikat gehört zu den 2022 bei NVIDIA gestohlenen | nein |
| Von jemand anderem signiert | Die Datei ist unverändert, stammt aber nicht von NVIDIA. Steht „Name nicht bestätigt“ dabei, hat sich der Unterzeichner den Namen selbst gegeben | erst nach deiner Freigabe |
| Nicht signiert | Bei Mods üblich. Über die Herkunft ist nichts bekannt | erst nach deiner Freigabe |
| Signatur nicht prüfbar | Der Grund steht dabei | erst nach deiner Freigabe |

Die Freigabe erteilst du im lokalen Katalog mit **Trotzdem verwenden**. Sie gilt nur für genau diese Datei. Dateien aus einem Katalog früherer Versionen prüft die App beim ersten Öffnen der Seite nach. Bereits installierte Dateien bleiben, und das Original des Spiels darf immer zurück, gleich was die Prüfung ergibt.

Grenzen der Prüfung:

- Ob ein Zertifikat später widerrufen wurde, prüft die App nicht. Dafür wäre eine Netzabfrage nötig. Nur die beiden bekannten gestohlenen Zertifikate sind fest gesperrt.
- Anerkannt werden nur die drei Stammzertifikate, auf die NVIDIAs bisherige Signaturen zurückgehen. Wechselt NVIDIA die Zertifizierungsstelle, meldet die App „nicht prüfbar“, bis sie aktualisiert ist.
- Ein abgelaufenes Zertifikat stört nicht, wenn ein Zeitstempel belegt, dass die Unterschrift vorher entstand.
- Eine gültige Signatur sagt nichts darüber, ob das Spiel mit der Version funktioniert.

### Streamline

Manche Spiele binden DLSS über NVIDIA Streamline ein. Das sind die Dateien `sl.interposer.dll`, `sl.common.dll` und weitere `sl.*.dll`. Sie gehören zusammen, deshalb wechselt die App immer alle Dateien eines Ordners gemeinsam auf eine Version. **NVIDIA-Versionen abrufen** liest auch die Streamline-Versionen, **Streamline laden** holt nur die benötigten Dateien aus NVIDIAs Archiv.

**Nicht jedes Spiel startet mit einer anderen Version.** Startet es nicht, wieder **Original des Spiels** wählen und das Profil aktivieren.

Die App lehnt einen Wechsel ab, wenn

- `sl.interposer.dll` oder `sl.common.dll` im Ordner fehlt,
- im Ordner weitere `sl.*.dll` liegen, die NVIDIA nicht oder nicht mehr veröffentlicht,
- das Spiel Streamline 1 nutzt oder die Hauptversion nicht passt,
- die neue Version älter ist als die des Spiels,
- das Spiel Streamline vor 2.3 mit Reflex nutzt und `sl.pcl.dll` fehlt,
- eine Datei nicht von NVIDIA signiert ist. Eine Freigabe gibt es hier nicht.

Grundlage sind die [Hinweise und das Änderungsprotokoll von NVIDIA](https://github.com/NVIDIA-RTX/Streamline). NVIDIA sagt nicht zu, dass sich Streamline in fertigen Spielen von Hand austauschen lässt.

### Native Linux-Spiele

Native Spiele nutzen `libnvidia-ngx-dlss.so`, `libnvidia-ngx-dlssd.so` und `libnvidia-ngx-dlssg.so`, mit der Version am Ende des Dateinamens. NVIDIA [beschreibt den Austausch](https://docs.nvidia.com/datacenter/tesla/driver-installation-guide/620/gaming.html) so: Die neue Datei kommt neben die alte, das Spiel lädt die neueste. Genau das macht die App. Vorhandene Dateien und Verknüpfungen ändert sie nicht. **Original des Spiels** entfernt die hinzugefügte Datei wieder.

- Nur neuere Versionen als die des Spiels sind möglich, eine ältere würde nicht geladen.
- Die App prüft Aufbau, Name und Version. NVIDIA schützt diese Dateien mit einem eigenen Verfahren und hat keine Prüfung dafür veröffentlicht. Im Katalog steht deshalb „nicht prüfbar“, und du gibst die Datei selbst frei. Auch nach dem Laden von NVIDIAs GitHub-Seite.
- Dateien ohne NVIDIAs Signaturabschnitt nimmt die App nicht an, weil Spiele sie nicht laden. Das betrifft zum Beispiel Version 310.6.0.
- Entfernt ein Spielupdate die alte Bibliothek, lässt die App die hinzugefügte liegen, damit dem Spiel nichts fehlt.
- Ob die neue Version läuft, zeigt die Profiloption **DLSS-Anzeige**. Sie setzt bei nativen Spielen `__NGX_SHOW_INDICATOR=1024`, wie NVIDIA es beschreibt.

`nvngx_dlssnr.dll` für DLSS Neural Rendering zeigt die App nur mit Version an. NVIDIA nennt bisher kein Spiel, das die Technik nutzt, und veröffentlicht die Datei nicht zum Austausch.

### Katalog aufräumen

Unter **DLL-Katalog → Lokaler Katalog** steht, wie viel Platz die Dateien belegen. **Alle Versionen** zeigt zu jeder Version Quelle, Größe, Signatur und wer sie noch braucht. Die Prüfsummen stehen unter **Details**. Die Dateien einer Streamline-Version bilden einen gemeinsamen Eintrag.

Als gebraucht gilt eine Version, wenn

- ein gespeichertes oder aktives Profil irgendeines Spiels sie verlangt, auch ein beschädigtes,
- sie über einen Wechsel in einem Spiel liegt oder der Rückweg dieses Wechsels zu ihr führt,
- sie zu einem unterbrochenen Wechsel gehört,
- du sie in diesem Fenster gerade ausgewählt hast.

Alles andere lässt sich einzeln mit **Entfernen** oder gesammelt mit **Unbenutzte entfernen** löschen. Die App fragt vorher und prüft direkt vor dem Löschen noch einmal. Auch eine frisch geladene Version gilt als unbenutzt, solange kein Profil sie verwendet. Von NVIDIA veröffentlichte Versionen kannst du wieder laden, selbst importierte Dateien nur aus deiner eigenen Quelle.

Ist eine Profildatei oder das Protokoll einer Sicherung nicht lesbar, bleibt der ganze Katalog erhalten, bis das geklärt ist. Die Seite nennt die Datei. Gespeicherte Messungen halten keine Version fest. Wird eine solche Messung später als Entwurf geladen, muss die Version eventuell neu geladen werden.

### Spielordner bestätigen

Lässt sich der Spielordner nicht sicher bestimmen, zeigt **Spiele** den vermuteten Ordner und fragt, ob er vollständig ist. Ohne Bestätigung sucht die App auch in den umgebenden Ordnern nach Anti-Cheat. Ein Fund bei einem Nachbarspiel kann dann den Wechsel sperren. Mit Bestätigung zählt nur noch der gezeigte Ordner. Funde darin sperren immer.

Die Bestätigung gilt für Dateiwechsel und Spielstart. Sie verfällt, wenn der Ordner ersetzt wird, wenn direkt darin Unterordner hinzukommen oder verschwinden oder wenn in der Umgebung ein neuer Fund auftaucht. Dann fragt die App erneut. Über **Bestätigung zurücknehmen** lässt sie sich jederzeit aufheben.

### Profile aus einem Unterordner übernehmen

Frühere Versionen haben bei manchen Launchern den Programmordner, zum Beispiel `bin/x64`, für das Spiel gehalten. Findet die App dort gespeicherte Profile, bietet sie unter **Spiele** die Übernahme an. Profile, aktives Profil und Messungen werden kopiert, die alten Dateien bleiben erhalten. Gleichnamige Profile bekommen den Unterordner als Zusatz. Sicherungen gelten ohne weiteres Zutun auch für den neuen Ordner. Ein Profilstarter mit der alten Kennung verwendet nach der Übernahme das neue aktive Profil.

### Ein Spiel verschieben

Am einfachsten vor dem Verschieben die Originale zurückholen: ein Profil ohne DLL-Auswahl aktivieren, dann verschieben und am neuen Ort das gewünschte Profil wieder aktivieren.

Liegen die getauschten Dateien schon am neuen Ort, erkennt die App sie an Platz und Prüfsumme wieder, bei Steam-Spielen zusätzlich an der Nummer des Spiels. Sie fragt dann unter **Spiele**, ob das Spiel verschoben wurde. Bis zur Antwort bleiben Aktivieren und Löschen gesperrt, weil die getauschte Datei sonst als Original gelten würde.

- **Ja, Wechsel und Profile übertragen** ordnet Sicherungen, Profile und Messungen dem neuen Ordner zu. Dateien im Spiel ändern sich dabei nicht. Danach lassen sich die Originale wie gewohnt zurückholen. Ein Profilstarter mit dem alten Ordner funktioniert weiter. Bricht die Übertragung ab, fragt die App erneut.
- **Nein, anderes Spiel** ist richtig, wenn ein anderes Spiel zufällig dieselbe DLSS-Version mitbringt. Die Datei gilt dann als dessen Original.

Passen zwei Ordner, etwa das Spiel und eine Kopie davon, überträgt die App erst, wenn du beim anderen Ordner **Nein, anderes Spiel** gewählt hast. Findet die App das Spiel nicht von selbst, seinen neuen Ordner über **+  Spielordner** hinzufügen. Eine Kopie erkennt sie nicht, solange das Spiel auch noch am alten Ort liegt.

## Profile aktivieren

Beim Aktivieren schreibt der Manager zuerst ein Protokoll und Sicherungen, tauscht dann jede Datei einzeln und prüft jeden Schritt. Bisher unbekannte Originale kommen in den lokalen Katalog, außer ihre Signatur ist beschädigt. Die Sicherung enthält sie in jedem Fall. Erst wenn alle Dateien passen, gilt das Profil als aktiv. Scheitert ein Schritt, nimmt die App den Wechsel zurück und das bisherige Profil bleibt aktiv.

Dateien ohne festgelegte Version gehen auf das Original des Spiels zurück. Ein Profil ohne DLL-Auswahl stellt also alle vom Manager getauschten Dateien wieder her. Nach einem Spielupdate gilt die neue Datei als Original. Von Hand oder durch andere Programme getauschte Dateien kennt der Manager nicht und behandelt sie ebenfalls als Original. Lässt sich eine getauschte Datei nicht lesen, hält die App an und nennt sie.

Hat Steam das Spiel seit dem Wechsel aktualisiert und liegt die eingetauschte Version noch im Spiel, fragt die App vor dem Zurückholen nach. Das Update könnte genau diese Version mitgebracht haben, dann wäre das gesicherte Original zu alt. Am sichersten zuerst in Steam unter *Eigenschaften → Installierte Dateien* die Spieldateien überprüfen lassen. Fragt die App danach immer noch, gehört die Datei zum Spiel. Dann unter **Sicherungen** beim passenden Wechsel **Datei im Spiel behalten** wählen. Bei Spielen außerhalb von Steam und bei Wechseln aus Versionen bis 1.0.0-alpha.2 kennt die App den Stand des Spiels nicht und fragt nicht.

Die Aktivierung ist gesperrt bei laufendem Spiel, falls Dateien zu tauschen sind, bei einem unterbrochenen früheren Wechsel, bei fehlenden Versionen im Katalog, bei zu wenig freiem Speicher, bei Schutzmerkmalen und solange Steam für das Spiel ein Update vorgemerkt hat oder ausführt. Die Rückkehr zu den Originalen bleibt auch bei Schutzmerkmalen möglich. Fehlende Programme wie MangoHud oder Gamescope nennt die App als Hinweis, das Spiel startet dann ohne sie.

Während des Wechsels bleibt das Fenster offen. Wird es geschlossen, wartet es auf das Ende des Vorgangs. Jeder Wechsel legt eine eigene Sicherung an, der Datenordner wächst dadurch mit.

### Profile verwalten

Oben auf der Seite **Profile** steht, welches Profil im Spiel gilt. In der Liste trägt es den Zusatz „aktiv“. Was du darunter bearbeitest, wirkt erst nach **Aktivieren**.

- **Umbenennen** ändert nur den Namen, auch beim aktiven Profil. Einstellungen, getauschte Dateien und der Profilstarter bleiben, wie sie sind.
- **Löschen** fragt vorher nach. Beim aktiven Profil holt die App zuerst die Originale der getauschten Dateien zurück und löscht erst danach. Gelingt das nicht, etwa weil das Spiel läuft, bleibt das Profil erhalten und die App nennt den Grund. Danach ist kein Profil aktiv. Der Profilstarter startet das Spiel dann ohne Profil und meldet das bei jedem Start, bis ein anderes Profil aktiviert ist.
- **Exportieren** speichert die Einstellungen aus dem Editor als JSON-Datei, die sich mit **Importieren** wieder einlesen lässt. DLL-Auswahl, Ordner und eigene Pfade stehen nicht darin. Der Name des Profils ist beim Import der Dateiname.

Eingaben, die noch nicht gespeichert sind, bleiben beim Wechsel der Seite erhalten, ein Hinweis erinnert daran. Vor einem anderen Profil, einer Vorlage, einem anderen Spiel und vor dem Schließen des Fensters fragt die App, ob sie speichern oder verwerfen soll.

## Spielstart

Während eines laufenden Offline-Spiels kann **Spiele → Geladene Bibliotheken prüfen** die sichtbaren Dateizuordnungen unter `/proc` lesen. Es werden nur Prozesse des eigenen Benutzers mit einer eingebundenen Datei im gewählten Spielordner berücksichtigt. Die Anzeige nennt Bibliotheken und die Produktversion, solange auf der Festplatte noch dieselbe Datei liegt. Wurde sie seit dem Spielstart ersetzt, steht dort, dass die Version unbekannt ist. Ein Neustart des Spiels lädt die neue Datei. Ein eingebundenes Modul garantiert keine aktiven Effekte. Bei Containern oder eingeschränkten Rechten kann die Zuordnung fehlen.

Für Steam nach dem Aktivieren **Profilstarter kopieren** verwenden. Bei Steam unter *Eigenschaften → Allgemein → Startoptionen* eintragen. Bisherige Optionen vor dem Ersetzen sichern. Die App liest Steams Startoptionen und zeigt auf der Seite **Profile**, ob der Profilstarter für dieses Spiel richtig eingetragen ist. Steam schreibt neue Eingaben möglicherweise erst beim Beenden auf die Festplatte, bis dahin zeigt die App den alten Stand. Lässt sich der Eintrag nicht feststellen, etwa bei mehreren Steam-Konten, sagt die App das. Starten lässt sich das Spiel in jedem Fall. Den Installationsort des Programms stabil halten. Der Starter prüft das aktive Profil und festgelegte Dateihashes. Er schreibt beim Spielstart keine DLLs. Vorhandene Einträge in `WINEDLLOVERRIDES`, `DXVK_CONFIG`, `VK_INSTANCE_LAYERS` und `DXVK_NVAPI_DRS_SETTINGS`, etwa von anderen Mods, bleiben erhalten. Nur für dieselbe DLL oder dieselbe Einstellung gilt die Angabe des Profils. Setzt das Profil ein FPS-Limit, entfällt ein vorhandenes `DXVK_FRAME_RATE`.

### Wann das Spiel startet und wann nicht

Der Starter meldet Abweichungen als Desktop-Benachrichtigung, sofern `notify-send` oder `gdbus` vorhanden ist. Das letzte Ergebnis mit Uhrzeit steht unter **Profile**, Probleme zusätzlich in der **Übersicht**. Mods sind hier festgelegte DLL-Versionen, OptiScaler (auch über Proton), DLSS Unlocked, dlssg-open, SM86, nv-vfg-vk, lsfg-vk und TrueHDR.

| Lage beim Start | Ergebnis |
|---|---|
| Alles passt | Start mit Profil |
| Gamescope, GameMode oder MangoHud fehlt | Start ohne dieses Programm, übriges Profil gilt |
| Eine Option wirkt mit der verwendeten Proton-Version nicht | Start ohne diese Option, übriges Profil gilt, die Meldung nennt den Grund |
| Kein Profil aktiv oder keine Profildatei, keine getauschten Dateien im Spiel | Start ohne Profil |
| Kein Profil aktiv oder keine Profildatei, aber getauschte Dateien im Spiel | Start ohne Profil mit Hinweis auf diese Dateien. Bei Anti-Cheat oder nicht vollständig prüfbarem Spielordner angehalten |
| Aktives Profil nicht lesbar oder ungültig, keine festgelegten DLLs oder Mods erkennbar | Start ohne Profil |
| Aktives Profil nicht lesbar oder ungültig, mit festgelegten DLLs oder Proxy-Mod | angehalten |
| Profildatei beschädigt oder aus einer neueren Version | angehalten, festgelegte Dateien sind nicht prüfbar |
| Spielordner nicht vollständig prüfbar, Profil ohne festgelegte DLLs und ohne Proxy-Mod, keine getauschten Dateien | Start ohne Profil |
| Spielordner nicht vollständig prüfbar, mit festgelegten DLLs, Proxy-Mod oder getauschten Dateien | angehalten |
| Spielordner verschoben, Profil ohne festgelegte DLLs und ohne Proxy-Mod, am alten Ort war nichts getauscht oder am neuen liegen eigene Dateien | Start ohne Profil |
| Spielordner verschoben, mit festgelegten DLLs, Proxy-Mod oder getauschten Dateien, oder neuer Ort unbekannt | angehalten, [Frage zum Verschieben](#ein-spiel-verschieben) beantworten |
| Getauschte Datei nicht lesbar | angehalten |
| Anti-Cheat gefunden, Profil ohne Mods und keine getauschten Dateien | Start ohne Profil |
| Anti-Cheat gefunden, Profil mit Mods oder getauschte Dateien im Spiel | angehalten |
| Festgelegte DLL fehlt oder hat eine andere Version, etwa nach einem Spielupdate | angehalten, Profil neu aktivieren |
| Steam ändert gerade die Dateien des Spiels, mit aktivem Profil oder getauschten Dateien | angehalten |
| Steam hat ein Update nur vorgemerkt | Start mit Profil, festgelegte DLLs werden wie immer geprüft |
| DLL-Wechsel läuft gerade | wartet bis zu drei Sekunden, dann angehalten |
| Früherer DLL-Wechsel unterbrochen | angehalten, unter **Sicherungen** abschließen |
| Protokoll einer Sicherung für dieses Spiel nicht lesbar | angehalten, unter **Sicherungen** ansehen und freigeben |
| Startoption unvollständig oder Spielprogramm nicht gefunden | angehalten |
| Steam läuft als Flatpak und sieht den Datenordner nicht | angehalten, Freigaben prüfen |
| Ein anderer Launcher läuft als Flatpak und sieht den Datenordner nicht | angehalten, Profilstarter dort austragen |

**Startoptionen kopieren** erzeugt alternativ die momentane statische Befehlszeile. Sie enthält keinen Prüfmechanismus für die gespeicherten Dateien. Die App schreibt die Steam-Konfiguration nicht eigenständig um. Für Steam als Flatpak braucht der Profilstarter zwei Freigaben, siehe [Steam als Flatpak](#steam-als-flatpak). Die statische Zeile kommt ohne sie aus.

Bei anderen Launchern den kopierten Profilstarter als vorangestellten Befehl eintragen, in Lutris „Command prefix“, in Heroic „Wrapper command“. Der Direktstart eines ausgewählten Windows-Programms verwendet `umu-run` mit genau der Proton-Version und dem Prefix, die im Launcher eingestellt sind. Ist eines davon nicht bekannt, läuft das Spiel mit Wine, verwaltet Bottles den Prefix oder fehlt `umu-run`, bietet die App keinen Direktstart an und nennt den Grund. Ein anderes Proton könnte den Prefix sonst umbauen. Linux-Versionen eines Spiels lassen sich direkt starten. Launcher-spezifische Anmeldungen, Argumente und Stores sind über den eigentlichen Launcher zu starten. Eigene Shellbefehle übernimmt die App beim Import alter JSON-Profile nicht.

### Steam als Flatpak

Ein Flatpak läuft in einem abgeschotteten Bereich, dem Sandkasten. Steam sieht dort weder das Programm noch die Profile. Gehört ein Spiel zu diesem Steam, steht „Steam (Flatpak)“ neben seinem Namen, und die Seite **Profile** zeigt unter **Profilstarter in Steam**, welche Freigaben fehlen. Die App ändert keine Rechte, den Befehl führst du selbst aus.

1. Steam ganz beenden.
2. Den angezeigten Befehl kopieren und in einem Terminal ausführen. Bei einer Installation mit `install.sh` sieht er so aus, mit deinem Benutzernamen:

   ```sh
   flatpak override --user --filesystem='/home/NAME/.local/bin/dlss-manager:ro' --filesystem='/home/NAME/.local/share/dlss-manager' com.valvesoftware.Steam
   ```

   Er erlaubt nur zwei Dinge: das Programm zu lesen und den Datenordner zu lesen und zu beschreiben. Der Starter braucht das Schreibrecht für seinen Bericht, die Laufprotokolle und die Sperre gegen gleichzeitige DLL-Wechsel.
3. Steam starten, dann den Profilstarter wie gewohnt in die Startoptionen eintragen.

Zum Rückgängigmachen zuerst den Profilstarter aus den Startoptionen löschen. Dann denselben Befehl mit `--nofilesystem` statt `--filesystem` und ohne `:ro` ausführen. Die App zeigt ihn unter **Freigaben zurücknehmen**, und `dlss-manager --starters` nennt ihn ebenfalls.

- Nicht den ganzen Benutzerordner freigeben. Steam als Flatpak startet mit den Freigaben `home` oder `host` nicht mehr.
- Freigaben gelten erst nach einem Neustart von Steam. Auch nach einem Update des DLSS Managers Steam einmal neu starten, sonst läuft dort vermutlich weiter die alte Version.
- Fehlt nur der Datenordner, hält der Starter das Spiel an und nennt den Grund. Fehlt das Programm, startet das Spiel ohne jede Meldung nicht.
- Die App liest die eingetragenen Freigaben, die Rechte eines laufenden Steam und vergleicht, ob die C-Bibliothek (glibc) im Flatpak neu genug für den Starter ist. Ob er dort wirklich läuft, zeigt erst **Letzter Start über den Profilstarter**.
- Gamescope, GameMode, MangoHud und Vulkan-Layer vom System sind im Sandkasten nicht nutzbar. Steam braucht sie dort als eigene Flatpak-Pakete. Die App kann das nicht prüfen. Fehlende Programme lässt der Starter weg und meldet das.
- Ein laufendes Spiel erkennt die App auch dann, wenn seine Dateien im Sandkasten unter einem anderen Pfad liegen.

**Nicht erprobt:** Die Schritte folgen den Handbüchern und dem Quelltext von [Flatpak](https://docs.flatpak.org/en/latest/flatpak-command-reference.html) und dem [Steam-Paket](https://github.com/flathub/com.valvesoftware.Steam). Mit einem echten Steam als Flatpak wurden sie noch nicht getestet. Für andere Launcher als Flatpak, etwa Heroic oder Lutris, gibt es keine Unterstützung.

## Startoptionen und Proton-Version

Welche Optionen wirken, hängt davon ab, womit das Spiel läuft. Die App liest Art und Version des Runners aus dem Launcher und zeigt sie unter **Profile**. Wirkt eine Option dort nicht, steht der Grund bei **Aktivieren**, zusammen mit den Versionen, die sie unterstützen. Solche Optionen werden nicht gesetzt.

Der Profilstarter prüft das bei jedem Spielstart erneut, und zwar anhand des Startbefehls, den er vom Launcher bekommt. Wurde in Steam inzwischen eine andere Proton-Version gewählt, gelten deren Regeln. Lässt sich der Runner nicht bestimmen, setzt die App alle gewählten Optionen und sagt, dass die Prüfung nicht möglich war.

Die Grenzen stammen aus den öffentlichen Quellen der Projekte, Stand Dezember 2026. Proton steht für die Fassungen von Valve.

| Option | Proton | Proton Experimental | GE-Proton | CachyOS-Proton |
|---|---|---|---|---|
| DLSS-Vorgaben (Modus, Modell, Frame Generation, Streamline, Neural Rendering) | ab 10.0-1 | ab 18.02.2025 | ab 9-26 | ab 20250227 |
| DLSS-Anzeige | ab 10.0-1 | ab 04.03.2025 | ab 9-26 | ab 20250227 |
| GE / CachyOS Upgrade | nein | nein | ab 10-26 | ab 20250714 |
| Streamline-Upgrade, nur zusammen mit dem Upgrade | nein | nein | ab 11-13 | nein |
| NVIDIA NGX Updater | ja | ja | ja | ja |
| Natives HDR ohne Gamescope | nein | nein | ab 10-1 | ab 20250515 |
| TrueHDR ohne Gamescope, Wine Wayland | nein | nein | ab 10-1 | ab 20250509 |
| FPS-Limit für DirectX 9 bis 11 | ab 8.0-5 | ja | ab 9-1 | ja |
| FPS-Limit für DirectX 12 | ab 9.0-4 | ab 28.06.2024 | ab 9-8 | ab 20241206 |
| OptiScaler über Proton | nein | nein | ab 11-12 | ab 20261014 |
| Mehrfach-FG von DLSS Unlocked | nein | nein | ab 11-2 | ab 20250807 |
| dlssg-open | ab 10.0-1 | ja | ab 10-1 | ab 20250509 |
| Reflex-Layer für Vulkan-Spiele | nein | nein | ab 11-2 | ab 20260319 |
| Shader Execution Reordering | ab 11.0-2 | ab 06.05.2026 | ab 11-1 | ab 20260429 |
| Opacity Micromaps, ohne Schalter | nein | ab 22.05.2026 | ab 11-1 | ab 20260519 |
| Wine HAGS | nicht belegt | nicht belegt | nicht belegt | nicht belegt |

Video FG, lsfg-vk, Smooth Motion und TrueHDR sind Vulkan-Layer und hängen nicht von Proton ab. TrueHDR braucht zusätzlich eine HDR-Ausgabe, also Wine Wayland oder Gamescope. Bei Wine ohne Proton und bei anderen Proton-Fassungen lässt sich das meiste nicht prüfen. Linux-Versionen von Spielen nehmen keine DLSS-Vorgaben an. Dort wirken die Vulkan-Layer, Gamescope, MangoHud, GameMode und die DLSS-Anzeige für Super Resolution.

### Einzelne Optionen

- **FPS-Limit** gilt für DirectX-Spiele über DXVK und VKD3D-Proton. Mit Gamescope begrenzt stattdessen Gamescope das Bild, auch bei Vulkan- und Linux-Spielen.
- **Gamescope** braucht eine Auflösung, sonst verwendet es 1280 × 720. Die Variablen des Profils gelten nur für das Spiel und nicht für Gamescope selbst. Wine Wayland bleibt in Gamescope aus.
- **DLSS-Anzeige** wird im Prefix gespeichert. Nach dem Abschalten im Profil setzt der Profilstarter sie beim nächsten Start einmal zurück. Eine kopierte feste Startzeile kann das nicht.
- **GE / CachyOS Upgrade** und **NVIDIA NGX Updater** erlauben immer auch die neueren Dateien für Super Resolution, Ray Reconstruction und Frame Generation. „–“ beim Modell lässt die Wahl des Spiels bestehen, auch dort, wo Proton sonst das neueste Modell setzen würde.
- **Lossless Scaling · lsfg-vk** übernimmt mit einem Profilnamen dieses Profil aus der eigenen Konfiguration von lsfg-vk. Ohne Namen setzt die App nur den Faktor. Die Konfigurationsdatei samt Pfad zu Lossless Scaling wird dann nicht gelesen.
- **TrueHDR** nimmt eine Spitzenhelligkeit von 400 bis 2000 Nits an. Werte früherer Profile außerhalb dieses Bereichs setzt die App auf die nächste Grenze.
- **OptiScaler über Proton** lädt Proton selbst. **OptiScaler · selbst installiert** verwendet die Dateien im Spielordner. Für beides gelten die Regeln für Mods.
- **Smooth Motion · SM86** startet mit **Im Spiel umschaltbar** ausgeschaltet. Umgeschaltet wird mit `smtoggle` aus dem Projekt.
- **Neural Rendering** hat keine Modellauswahl. Laut NVIDIA nutzt derzeit kein Spiel diese Modelle.
- Die Vorlage **Niedrige Latenz** schaltet DLSS Frame Generation ab. Reflex zusätzlich im Spielmenü einschalten. Der Reflex-Layer ist nur für Vulkan-Spiele nötig.

## Letzter Lauf

Ein Profil fordert Einstellungen an. Ob sie angekommen sind, zeigen oft die Protokolle von DXVK-NVAPI und der Vulkan-Layer. Der Profilstarter legt sie für jeden Lauf in einem eigenen Ordner ab. **Spiele → Letzter Lauf** wertet sie aus und nennt Datum, Runner und Profil. Dazu das Spiel einmal mit aktivem Profil über den Profilstarter starten. Die feste Zeile aus **Startoptionen kopieren** zeichnet nichts auf. Bei Steam als Flatpak liegen die Protokolle im selben Datenordner, sobald die [Freigaben](#steam-als-flatpak) eingetragen sind.

| Anzeige | Bedeutung |
|---|---|
| **Im Protokoll bestätigt** | Die Einstellung kam an. Bei DLSS-Vorgaben hat das Spiel oder DLSS den Wert abgefragt und genau diesen bekommen. |
| **Protokoll widerspricht** | Im Protokoll steht ein anderer Wert, eine Ablehnung oder eine fehlende Vorgabe. |
| **Nicht feststellbar** | Es gibt keinen Nachweis. Darunter stehen der Grund und was weiterhilft. Das heißt nicht, dass die Option unwirksam war. |
| **Weggelassen** | Der Profilstarter hat die Option nicht angefordert, zum Beispiel weil die Proton-Version dafür zu alt ist. |

- Beim Zeigen mit der Maus auf einen belegten Eintrag erscheinen Datei und Uhrzeit. **Quellen und weitere Angaben** zeigt alle ausgewerteten Protokolle, dazu Grafikkarte und Treiber, sofern sie darin stehen.
- Ein Protokoll sagt nichts über Bildqualität und Leistung. Dafür gibt es die [Messungen](#messungen).
- Viele Spiele fragen DLSS-Vorgaben erst ab, wenn eine Szene geladen ist. Danach **Neu auswerten** wählen, das geht auch bei laufendem Spiel.
- Für Smooth Motion hebt die App das Protokoll nur auf, weil NVIDIA seinen Aufbau nicht beschreibt. Für FPS-Limit, HDR durch Proton, Wine Wayland, lsfg-vk und OptiScaler gibt es kein Protokoll, das die App auswerten kann.
- Linux-Versionen von Spielen verwenden kein DXVK-NVAPI. Dort lassen sich nur nv-vfg-vk und nv-hdr-vk auswerten.
- Ist `DXVK_NVAPI_LOG_LEVEL`, `DXVK_NVAPI_LOG_PATH`, `NVPRESENT_LOG_FILE` oder `NVPRESENT_LOG_LEVEL` schon gesetzt, bleibt der Wert unverändert. Die Seite nennt ihn unter **Quellen und weitere Angaben**. Liegt das Protokoll deshalb an anderer Stelle, wertet die App es nicht aus.

Wie viel geschrieben wird, bestimmt im Profil **Erweitert → Protokoll beim Start**. **Kurz** ist die Vorgabe und schreibt nur wenige Zeilen. **Ausführlich** schaltet zusätzlich NVIDIAs Fehlersuche für Smooth Motion ein und kann Leistung kosten. Mit **Aus** wird kein Lauf aufgezeichnet.

Je Spiel bleiben höchstens fünf Läufe erhalten. Belegen die älteren zusammen mehr als 64 MB, löscht der nächste Start die ältesten davon. Von sehr großen Protokollen wertet die App nur Anfang und Ende aus. Die Dateien liegen im Datenordner unter `evidence/`, sind nur für den eigenen Benutzer lesbar und bleiben auf dem Rechner. Lässt sich der Ordner nicht anlegen oder antwortet das Laufwerk nicht innerhalb einer Sekunde, startet das Spiel ohne Protokoll.

## Profilregeln

- Jede Installation hat eigene benannte Profile. Die globale Vorgabe gilt für neue Installationen ohne gespeicherte Profile. Ist ihre Datei beschädigt, überschreibt die App sie nicht, sondern nennt Grund und Pfad und bietet an, sie beiseitezulegen. Lokale Dateipfade bleiben auf das Spiel beschränkt.
- Dateien ohne festgelegte Version stehen auf **Original des Spiels**. Beim Aktivieren holt der Manager diese Originale zurück, falls er sie vorher getauscht hat.
- Profile speichern ihre Einstellungen mit Namen und einer Formatnummer. Profile aus 1.0.0-alpha.1 werden beim ersten Speichern umgestellt, die alte Datei bleibt mit der Endung `.alpha1.json` erhalten. Unbekannte Angaben, etwa aus einer neueren Version, schalten nur das betroffene Profil ab. Sein Inhalt bleibt in der Datei stehen.
- Mehrere Fenster überschreiben sich nicht gegenseitig. Wurde dasselbe Profil inzwischen woanders geändert, umbenannt oder gelöscht, meldet die App das und speichert, löscht oder aktiviert erst beim zweiten Versuch. Offene Fenster übernehmen fremde Änderungen, solange sie keine eigenen nicht gespeicherten Eingaben haben.
- Für lokale DLL-Pins die Quelle **Lokale Spieldateien** wählen. GE/CachyOS-Upgrade und NGX-Updater sind alternative Quellen.
- Modus, SR- und RR-Modell sind getrennt. Auf RTX 20 und 30 mit K beginnen. Für die Wirksamkeitskontrolle die DLSS-Anzeige im Spiel verwenden. Ein gesetzter Wert in der Startvorschau dokumentiert die Anforderung.
- Nur einen Erzeuger für Zwischenbilder verwenden. Bei externen Verfahren das integrierte FG deaktivieren. DLSS FG benötigt passende Spielunterstützung, Smooth Motion oder VFG arbeiten auf dem fertigen Bild. DLSS Unlocked, OptiScaler, dlssg-open, SM86 und lsfg-vk erfordern eine passende externe Installation. Für Proxy-Mods den tatsächlich installierten Dateinamen wählen. Den internen Mod-Modus im zugehörigen Menü einstellen.
- TrueHDR ist für SDR-Inhalte bestimmt. HDR-Ausgabe im Desktop oder in Gamescope aktivieren. VFG plus HDR verwendet eine definierte Reihenfolge. Die externen Prüfungen `nvhdr doctor` und `nvvfg doctor` starten unter **System** mit **TrueHDR testen** und **VFG testen**. Ist ein Programm nicht installiert, ist der Knopf grau und der Grund steht darunter. Die App sucht die Programme im Suchpfad und in ihren üblichen Ordnern `~/.local/share/nv-hdr-vk` und `~/.local/share/nv-vfg-vk`. Beide rechnen ein Testbild auf der Karte, das kann über eine Minute dauern. Die Ausgabe erscheint auch dann, wenn die Prüfung Probleme findet.
- Keine Mods oder DLL-Wechsel bei geschützten Spielen. Die Suche nach Anti-Cheat-Dateien und die Prüfung laufender Prozesse sind unvollständig, insbesondere bei getrennten Prefixes und Sandboxes. Fehlende Treffer sind keine Freigabe.
- Ein Spiel gilt als geschützt, wenn bekannte Dateien oder Ordner eines Anti-Cheats gefunden werden oder das Steam-Spiel in der eingebauten Liste von [AreWeAntiCheatYet](https://github.com/AreWeAntiCheatYet/AreWeAntiCheatYet) mit einem Anti-Cheat steht. Die Liste ist eine Momentaufnahme und unvollständig. VAC und FairFight prüfen anders und führen nur zu einem Hinweis. Auch dort keine veränderten Dateien online verwenden.
- Als unvollständig gilt die Suche bei nicht lesbaren Ordnern, bei Verknüpfungen auf Ordner außerhalb des Spiels, bei verknüpften `nvngx`-DLLs, ab 500.000 Einträgen und wenn ein Spiel in einer Steam-Bibliothek liegt, Steam es dort aber nicht führt. Dann bleiben Dateiwechsel gesperrt. Unter **Spiele** steht „Unvollständige Prüfung“ mit der betroffenen Stelle und einer Lösung. Danach **Neu prüfen** wählen.
- Unlocks gehören zur Grafikkarte und nicht zum Spielprofil. Sie stehen auf der eigenen Seite [Unlocks](#unlocks). Die App erkennt sie und schreibt auf Wunsch ein Skript zum Einrichten oder Zurücknehmen. Ausführen musst du es selbst im Terminal.

## Unlocks

Manche NVIDIA-Karten sind ab Werk gebremst oder nutzen eine Fähigkeit nicht. Freie Projekte heben einzelne dieser Grenzen auf. Die Seite **Unlocks** zeigt für jede Karte Chip, Generation, Treiber, Version und Speicherfenster, dazu jeden bekannten Unlock mit seinem Zustand. Oben steht, welcher Treiber geladen ist und ob der Community-Treiber nvdriver eine Karte steuert.

**Wichtig vorab:** Die Befehle zum Einrichten stammen aus den Quellen der Projekte. Ausprobiert ist nur der Bau von gpu-unlock unter Ubuntu 26.04: Die Pakete entstehen und das Modul lässt sich übersetzen. Installiert wurde nichts. Alles andere ist nur gelesen. Der Plan nennt den Stand jeweils oben. Es gibt keinen Test auf echter Hardware, weder für das Einrichten noch für den Rückweg. Ein Fehlschlag kann bedeuten, dass der Rechner nicht normal startet. Halte den Rückweg bereit, bevor du anfängst.

### Was die Unlocks bringen

| Unlock | Bringt | Bringt nicht |
|---|---|---|
| Tensor-Durchsatz (gpu-unlock, turing-unlock, nvdriver) | Hebt die halbierte Rate der Tensor-Kerne auf. Schnellere KI-Berechnungen und Bildgenerierung in FP16 und BF16, auf RTX 20 nur in FP16. | Keinen Gewinn in Spielen. Bei GGUF-Modellen in Q4 fast nichts. RTX 50 wird nicht unterstützt. |
| Resizable BAR | Der Prozessor erreicht den ganzen Grafikspeicher auf einmal. Voraussetzung für P2P. Wird im BIOS/UEFI eingeschaltet. | Keinen zugesagten Gewinn in Spielen. Je nach Titel ändert sich nichts oder es wird langsamer. |
| P2P zwischen zwei Karten | Direkter Datenaustausch für KI-Modelle, die auf mehrere Karten verteilt sind. | Nichts mit nur einer Karte und nichts in Spielen. |
| NVENC-Sitzungen (nvdriver) | Mehr gleichzeitige Video-Encoder-Sitzungen. | Eine einzelne Aufnahme wird weder schneller noch besser. |
| Abgeschaltete TPCs (nvdriver) | Versuch, abgeschaltete Recheneinheiten auf RTX-40-Karten einzuschalten. Sehr experimentell. | Ein Nutzen ist nicht belegt. |

### Was die Zustände bedeuten

- **Angefordert:** Eine Einstellung verlangt den Unlock. Ob er wirkt, ist damit nicht gesagt.
- **Gemeldet:** Kernel oder Treiber melden für diesen Start Erfolg. Das belegt den Eingriff, nicht das Tempo. Das zeigt erst eine Messung vorher und nachher.
- **Unbekannt:** Es fehlt ein Nachweis, zum Beispiel weil dein Benutzer das Kernel-Protokoll nicht lesen darf. Das heißt nicht, dass der Unlock fehlt.
- **Nach Standby verloren:** Die Karte wurde zwischendurch abgeschaltet und die Freischaltung ist weg.

Unter jedem Zustand stehen die Nachweise mit Quelle und Zeit.

### Risiken

- Zu den Projekten gibt es einzelne Berichte über harte Abstürze, fehlendes Bild beim Start, Karten, die nach dem Standby ausfallen, und falsche Rechenergebnisse ohne Fehlermeldung. Der Plan nennt die Risiken für deine Karte und verlinkt die Berichte.
- Das Projekt turing-unlock warnt vor möglichen Hardwareschäden durch höhere Leistungsaufnahme.
- Falsch eingerichtetes P2P kann Daten verlieren, obwohl der Treiber OK meldet. Die dafür nötige Option `iommu=pt` schwächt den Schutz vor fremden DMA-Zugriffen.
- nvdriver rät selbst vom täglichen Einsatz auf dem Desktop ab.
- NVIDIAs Treiberlizenz verbietet das Umgehen technischer Beschränkungen. Folgen für die Garantie sind ungeklärt.

### Einrichten mit Probelauf

1. **Einrichten …** beim gewünschten Unlock öffnen. Hürden und Risiken lesen, auch die verlinkten Berichte.
2. **Probelauf** gewählt lassen. Das Modul wird installiert, die Einstellungen im Startmenü bleiben unverändert. Die Startabbilder in `/boot` werden dabei neu erzeugt und enthalten danach das Modul und seine Firmware. Je Kernel sollten dort gut 100 MB frei sein. Du trägst die Option einmal von Hand im Startmenü ein. Sie gilt nur für diesen einen Start.
3. Unter **Rückweg** das Skript speichern, am besten auch auf einem anderen Gerät.
4. Das Kästchen zu den Risiken ankreuzen und **Im Terminal öffnen** wählen, oder das Skript kopieren und selbst starten. Es hält bei Handgriffen an, fragt selbst nach dem Passwort und startet den Rechner nicht neu. Die App läuft nie mit Administratorrechten.
5. Neu starten und prüfen. Erst nach einem gelungenen Probelauf **Dauerhaft einrichten** wählen.

Die Quellen der Projekte landen in `${XDG_DATA_HOME:-~/.local/share}/dlss-manager/quellen/`, die geöffneten Skripte daneben in `unlocks/`. Für Resizable BAR, P2P und nvdriver beschreibt der Plan vor allem Handgriffe und verweist auf die Anleitungen der Projekte.

Gut zu wissen:

- gpu-unlock lädt rund 370 MB von NVIDIA und entnimmt daraus nur Firmware für den Unlock. Der installierte Treiber bleibt, seine Version ist dafür egal. Auch der gepatchte Treiber für P2P darf daneben laufen.
- Freigeschaltet werden nur die Karten, deren PCI-Adresse in der Startoption steht. Andere Karten im Rechner bleiben unberührt.
- turing-unlock lässt sich zurzeit nicht bauen, weil eine benötigte Datei nicht mehr abrufbar ist (Stand 30.12.2026). gpu-unlock deckt dieselben Karten ab.
- P2P zwischen zwei Generationen braucht zusätzlich eine gepatchte libcuda. Zwei verschiedene Chips derselben Generation, etwa RTX 5070 Ti und RTX 5060 Ti, lehnt CUDA laut Berichten ab, obwohl der Treiber OK meldet. Der Plan verlinkt die Abhilfe.
- Die gepatchten P2P-Module werden unter Ubuntu nicht benutzt, solange Module aus den Treiberpaketen unter `updates/dkms` liegen. Die Anleitung des Patches nimmt NVIDIAs eigenen Installer.

### Prüfen

Wurde ein Skript aus der App geöffnet, steht oben auf der Seite **Einrichtung prüfen**, bis du es abschließt oder verwirfst. Das Prüfskript liest nur. Es zeigt die Meldungen des Moduls, ob alle Karten da sind und ob die Karte Fehler meldet. Danach **Erneut prüfen** wählen. Für das Tempo misst du außerhalb der App dieselbe Berechnung vor und nach dem Unlock und trägst die Werte unter **Messungen → Tensor-Durchsatz vergleichen** ein. P2P erst benutzen, wenn ein kopiertes Muster in beide Richtungen Byte für Byte stimmt.

### Rückweg

- **Rechner startet nicht mehr:** Im Startmenü den Eintrag bearbeiten (bei GRUB mit der Taste `e`) und die Option `gpu_unlock.targets=…` oder `turing_unlock.targets=…` löschen. Nach einem Probelauf genügt ein normaler Neustart.
- **Rechner startet:** **Zurücknehmen …** öffnen und das Skript wie beim Einrichten ausführen. Es entfernt die Startoption und auf Wunsch die Pakete. Nach einem beendeten Probelauf entfernt derselbe Knopf nur noch die Pakete. Auf Systemen ohne Paket des Projekts fehlt er, dort hilft die Anleitung des Projekts.
- **Karte verhält sich danach noch seltsam:** Rechner ganz ausschalten und vom Strom trennen. Der Tensor-Unlock steht nur in Registern der Karte.

### Kommandozeile

`dlss-manager --json` gibt den Bericht als JSON aus. `--plan` gibt ein Skript aus und führt nichts aus.

```sh
dlss-manager --plan gpu_unlock 0000:01:00.0 --trial > einrichten.sh
dlss-manager --plan gpu_unlock 0000:01:00.0 --verify
dlss-manager --plan gpu_unlock 0000:01:00.0 --undo > rueckweg.sh
dlss-manager --plan p2p 0000:01:00.0,0000:02:00.0
```

Möglich sind `gpu_unlock`, `turing_unlock`, `resizable_bar`, `nvdriver_tensor`, `nvdriver_nvenc`, `nvdriver_tpc`, `nvdriver_p2p`, `nvdriver_resizable_bar` und `p2p`. Die PCI-Adresse steht auf der Seite **Unlocks**. `--undo` beschreibt den Rückweg vom jetzigen Zustand aus, vor dem Einrichten also den Rückweg, den das Einrichten braucht. Bei falschen Angaben endet der Aufruf mit Code 2, ohne passenden Plan mit Code 1.

## Messungen

MangoHud für das Spiel aktivieren. Für die Vergleichsmessung in MangoHud `log_interval=0` für einzelne Frames einstellen und eine Rohdaten-CSV mit der Spalte `frametime` in Millisekunden aufnehmen. Das Spiel vor jeder Messung aufwärmen. Aufnahme nach dem Aufwärmen beginnen. Die Zusammenfassung von MangoHud enthält keine vollständige Zeitreihe.

Unter **Messungen** Szene und Auflösung eintragen. Den Messpunkt nur dann als gerendert oder ausgegeben markieren, wenn die Reihenfolge der Layer bekannt ist. Pro Profil mindestens drei unabhängige Durchläufe samt Stabilität und Bildfehlern dokumentieren. Jede CSV muss mindestens 100 gültige Stichproben enthalten. Die App erkennt Duplikate am Dateiinhalt und speichert Kennzahlen mit dem aktuellen Profil und den vorgefundenen Dateiversionen. Sie kann die tatsächlich während eines früheren Laufs benutzte DLL nicht aus der CSV rekonstruieren.

Die FPS je Lauf ergeben sich aus der mittleren Frametime. Das 1%-Low verwendet die mittlere Dauer der langsamsten 1 % aller erfassten Frames. p99 benennt die 99. Perzentile der Framezeiten. Die Empfehlung setzt mindestens zwei stabile Gruppen mit je drei Läufen, einen bekannten Messpunkt, getrennte FPS-Bereiche und vergleichbare 1%-Lows voraus. Geänderte erkannte Treiber, Spielbuilds und Runner werden getrennt ausgewertet. Fehlende Versionsinformationen bei manuellen Installationen im Szenarionamen ergänzen.

Ist die Messdatei eines Spiels beschädigt, überschreibt die App sie nicht. Die Seite nennt Ort und Grund. **Datei beiseitelegen und neu beginnen** benennt sie um, sie bleibt mit der Endung `.bad` im selben Ordner.

**Als Entwurf laden** holt die gemessene Variante zurück. Die vorgemerkten Dateien im Katalog prüfen. Danach das Profil aktivieren. Der Tensorvergleich berechnet die relative Änderung zweier extern gemessener Durchsätze. Die App misst keine Eingabelatenz und startet keinen CUDA-Benchmark.

## Sicherungen und Daten

Ist die Liste der von Hand hinzugefügten Ordner oder die Merkliste offener Unlock-Prüfungen beschädigt, überschreibt die App sie nicht. Unter **Spiele** oder **Unlocks** stehen Grund und Ort. **Datei beiseitelegen und neu beginnen** benennt sie um, sie bleibt mit der Endung `.bad` erhalten.

Unter `${XDG_DATA_HOME:-~/.local/share}/dlss-manager/` liegen Katalog, Ordnerliste, Profile, Messdaten, Sicherungen, der letzte Startbericht und die Protokolle der letzten Läufe je Spiel. Diese Daten gehören zum Benutzer. Sicherungen können proprietäre Originaldateien enthalten. Nicht weitergeben oder ins Repository einchecken.

Für die Rückkehr zum Original genügt es meist, ein Profil ohne DLL-Auswahl zu aktivieren. Einzelne Wechsel lassen sich unter **Sicherungen** zurücknehmen. Bei mehreren Wechseln derselben Datei zuerst die jüngste Sicherung wiederherstellen. Die App nennt sie, falls eine ältere gewählt wurde. Welche die jüngere ist, hängt nicht von der Uhrzeit des Computers ab.

Nach einem Abbruch **Sicherungen** öffnen. Ein unterbrochener Vorgang ist gelb markiert und hält den Spielstart an. Zwei Wege führen heraus:

- **Wiederherstellen** entscheidet pro Datei. Dateien mit der gewechselten Version gehen auf den vorherigen Stand zurück. Dateien, die ein Spielupdate oder ein anderes Programm inzwischen geändert hat, bleiben unverändert und werden genannt. Dasselbe gilt für fehlende Dateien. Nach einem Spielupdate fragt die App vorher nach, siehe [Profile aktivieren](#profile-aktivieren). Während Steam die Dateien des Spiels ändert, wartet die Wiederherstellung. Ein nur vorgemerktes Update stört sie nicht.
- **Aktuellen Stand übernehmen** ändert keine Spieldatei und schließt den Vorgang ab. Das hilft auch, wenn das Spiel gelöscht wurde. Danach lässt sich seine Sicherung entfernen, deshalb fragt die App nach. Wurde es nur [verschoben](#ein-spiel-verschieben), stattdessen das Spiel am neuen Ort öffnen. Ist nur ein Laufwerk nicht eingehängt, zuerst das Laufwerk einhängen. Die gesicherten Dateien bleiben im Datenordner.

Ist das Protokoll einer Sicherung nicht lesbar, steht sie ganz oben mit Ordner und Grund. Die App kann dann nicht wissen, ob ein Wechsel offen ist. Nennt der lesbare Rest noch das Spiel, sind dessen Start über den Profilstarter und weitere Wechsel gesperrt. Zuerst die Spieldateien im Launcher prüfen lassen, dann **Spiel freigeben** wählen. Die App merkt sich die Freigabe in einer zusätzlichen Datei. Protokoll und Sicherungskopien bleiben unverändert. Ist das Spiel nicht mehr zu erkennen, hält die App vorsorglich alle fertigen Sicherungen und den ganzen Katalog fest, bis du **Gesehen, Aufräumen erlauben** wählst.

Steht ein Vorgang auf „Durch spätere Wechsel erledigt“, ist die Datei danach zum Original zurückgekehrt oder durch ein Spielupdate ersetzt worden. Er lässt sich nicht mehr zurücknehmen, damit keine neuere Spieldatei überschrieben wird. Steht ein Vorgang auf „Vorbereitung“, endete er vor dem ersten Wechsel. Die Spieldateien sind dann unverändert, es ist nichts zu tun.

### Sicherungen aufräumen

Jeder Wechsel legt eine eigene Sicherung an, mit bis zu 60 MB je Datei. Als Name zeigt die App Datum und Uhrzeit in Ortszeit, bei mehreren in derselben Minute genauer. Beim Zeigen mit der Maus erscheint der Ordnername. Oben auf der Seite **Sicherungen** steht, wie viel Platz sie belegen und wie viel davon nicht mehr benötigt wird. Solche Sicherungen lassen sich einzeln mit **Entfernen** oder gesammelt mit **Nicht mehr benötigte entfernen** löschen, jeweils nach einer Rückfrage. Spieldateien ändern sich dabei nicht. Während eines Wechsels oder Spielstarts ist das Entfernen gesperrt.

Bei jeder anderen Sicherung steht, warum sie bleibt:

- Der Wechsel gilt noch oder ist unterbrochen. Nach **Wiederherstellen** lässt sie sich entfernen. Das gilt auch, wenn ein Spielupdate die Datei inzwischen ersetzt hat. **Wiederherstellen** lässt die neue Datei dann unverändert.
- Der Spielordner fehlt oder ist leer. Zuerst das Laufwerk einhängen und die Seite neu öffnen. Ein deinstalliertes Spiel erkennt die App daran, dass daneben noch andere Ordner liegen. Bei Steam genügt der Ordner `steamapps/common`.
- Im Spiel liegt noch die eingewechselte Version, obwohl der Vorgang abgeschlossen ist, oder ein späterer Wechsel baut auf ihr auf.
- Das Spiel liegt vermutlich in einem anderen Ordner, und dort sind noch getauschte Dateien. Es dort öffnen und die Wechsel übertragen.
- Ein anderes Protokoll ist nicht lesbar und könnte zu diesem Spiel gehören.
- Eine andere Sicherung braucht dieselbe Datei, und ihre eigene Kopie ist beschädigt.
- Ein Profil verlangt diese Version, und im Katalog fehlt sie. Das nimmt die App vorsorglich auch an, wenn sich nicht alle Profildateien lesen lassen.
- Die Datei im Spiel lässt sich nicht lesen.

Gelöscht werden nur die gesicherten Dateien. Das kleine Protokoll bleibt im Datenordner, erscheint aber nicht mehr in der Liste. Daran erkennt die App weiterhin, welche Datei das Original des Spiels ist. Sicherungen mit unlesbarem Protokoll entfernt die App nie. Bricht das Entfernen ab, bleibt der Eintrag stehen und lässt sich noch einmal entfernen.
