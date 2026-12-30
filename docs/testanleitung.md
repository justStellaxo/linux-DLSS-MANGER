# Testanleitung · erster Test mit einer echten RTX-Karte

Der Test dauert etwa eine halbe Stunde. Du tauschst die DLSS-Datei eines Spiels, prüfst im Spiel die Version und holst das Original zurück. Trage jedes Ergebnis unten in die [Liste](#ergebnis) ein, auch wenn etwas nicht klappt.

## Das brauchst du

- Linux-PC mit NVIDIA-RTX-Karte und installiertem NVIDIA-Treiber
- Steam, am einfachsten das normale Paket deiner Distribution, nicht Flatpak oder Snap
- ein **Offline-Spiel mit DLSS und ohne Anti-Cheat**, das über Proton läuft. In Steam unter *Eigenschaften → Kompatibilität* Proton 10 oder neuer wählen, erst damit gibt es die Anzeige aus Schritt 5.
- die beiden Paketdateien mit den Endungen `.tar.gz` und `.tar.gz.sha256` in einem gemeinsamen Ordner

Nimm kein Spiel, das du online spielst. Vor jedem Wechsel das Spiel beenden. Das Spiel während des Tests nicht verschieben und offene Updates in Steam vorher abschließen.

## Schritt für Schritt

**1. Paket prüfen und installieren**

Im Ordner mit den beiden Dateien ein Terminal öffnen und die Zeilen nacheinander ausführen, ohne `sudo`:

```sh
sha256sum -c dlss-manager-1.0.0-alpha.4-linux-x86_64.tar.gz.sha256
tar -xzf dlss-manager-1.0.0-alpha.4-linux-x86_64.tar.gz
cd dlss-manager-1.0.0-alpha.4-linux-x86_64
./install.sh
```

- **Du siehst:** nach der ersten Zeile „OK“, am Ende „Installiert unter …“. „DLSS Manager“ steht im Startmenü und öffnet sich.
- **Sonst:** Ohne „OK“ nicht installieren, die Dateien neu laden. Meldet der Installer einen Fehler, den Text notieren und hier aufhören.

**2. Spiel unverändert starten**

Das Spiel wie immer in Steam starten, im Grafikmenü DLSS einschalten, eine Szene laden, dann beenden.

- **Du siehst:** Das Spiel läuft ohne Fehler, DLSS lässt sich wählen.
- **Sonst:** Ein anderes Spiel nehmen. Der Fehler liegt dann nicht am DLSS Manager.

**3. Andere DLSS-Version wählen**

In DLSS Manager unter **Spiele** das Spiel anklicken. Unter **DLL-Katalog** auf **NVIDIA-Versionen abrufen** klicken, dann auf **SR laden**. Weiter unten steht bei `nvngx_dlss.dll` die installierte Version. Notiere sie. In der Auswahl darunter die geladene Version wählen, dann **Weiter zum Profil**.

- **Du siehst:** bei der Datei „installiert … (Original)“ und in der Auswahl die neue Version.
- **Sonst:** Fehlt das Spiel, seinen Ordner über **+  Spielordner** hinzufügen. Steht dort ein Anti-Cheat oder „Keine austauschbaren Dateien im Spiel gefunden.“, ein anderes Spiel nehmen. Ist die neueste Version schon installiert, links neben **SR laden** eine andere wählen.

**4. Profil aktivieren und in Steam eintragen**

Auf der Seite **Profile** einen Namen eintragen, zum Beispiel „Test“. Weiter unten **DLSS-Anzeige** ankreuzen. Dann im Feld **Aktivieren** den Haken setzen und auf **Aktivieren** klicken. Danach **Profilstarter kopieren** und in Steam beim Spiel unter *Eigenschaften → Allgemein → Startoptionen* einfügen. Stand dort schon etwas, vorher notieren.

- **Du siehst:** oben „Aktiv im Spiel: Test“ und „Dieses Profil ist aktiv und die DLLs passen.“
- **Sonst:** Rote Sätze im Feld **Aktivieren** nennen den Grund. Oft läuft das Spiel noch. Steht dort etwas zu Steam oder zu verschobenen Dateien, auf **Spiel ansehen** klicken und dem Hinweis folgen.

**5. Version im Spiel ablesen**

Das Spiel in Steam starten und eine Szene laden.

- **Du siehst:** im Bild, meist unten links, eine Einblendung mit der DLSS-Version. Es ist die neue aus Schritt 3.
- **Sonst:** Startet das Spiel nicht, steht der Grund unter **Profile** bei **Letzter Start über den Profilstarter**. Fehlt die Einblendung, prüfen, ob DLSS im Spiel an ist. Danach weiter mit Schritt 6.

**6. Letzten Lauf ansehen**

Das Spiel beenden. Unter **Spiele** das Spiel anklicken und nach unten zu **Letzter Lauf** gehen, dort **Neu auswerten** wählen.

- **Du siehst:** Datum, Proton-Version, Profil „Test“ und bei der DLSS-Anzeige „Im Protokoll bestätigt“.
- **Sonst:** Notiere, was unter „Protokoll widerspricht“ oder „Nicht feststellbar“ steht. Bei „Noch kein Lauf aufgezeichnet“ fehlt meist der Profilstarter in Steam.

**7. Original zurückholen und erneut starten**

Unter **DLL-Katalog** bei derselben Datei **Original des Spiels** wählen, **Weiter zum Profil**, Haken setzen, **Aktivieren**. Dann das Spiel noch einmal starten.

- **Du siehst:** Im Katalog steht wieder „(Original)“ mit der Version aus Schritt 3. Die Einblendung im Spiel zeigt dieselbe.
- **Sonst:** Fragt die App nach einem Update von Steam, zuerst die Spieldateien wie unten beschrieben überprüfen lassen und **Neu prüfen** wählen. Geht es aus einem anderen Grund nicht, unter **Sicherungen** beim Spiel **Wiederherstellen …** wählen. Hilft das nicht, in Steam unter *Eigenschaften → Installierte Dateien* die Spieldateien überprüfen lassen.

**8. Aufräumen**

Zuerst Schritt 7 abschließen, sonst bleibt die getauschte DLL im Spiel. Unter **Profile** den Haken bei **DLSS-Anzeige** entfernen, **Aktivieren** und das Spiel einmal starten, damit die Einblendung verschwindet. Dann den Profilstarter in Steam aus den Startoptionen löschen, sonst startet das Spiel nach dem Entfernen nicht mehr. DLSS Manager schließen und im Terminal ausführen:

```sh
~/.local/bin/dlss-manager-uninstall
```

- **Du siehst:** einen allgemeinen Hinweis zu Steam und eine Rückfrage. Nach `j` steht dort „DLSS Manager ist entfernt.“ Das Spiel startet weiter. Profile und Sicherungen bleiben auf der Festplatte.
- **Sonst:** Den Text des Skripts notieren. Es nennt den Grund und entfernt dann nichts.

## Ergebnis

Bitte keine Namen, Ordnerpfade, Seriennummern oder ganzen Protokolle eintragen.

| Angabe | Eintrag |
|---|---|
| Grafikkarte | |
| Treiberversion (Seite **System**) | |
| Distribution und Desktop | |
| Steam: Paket, Flatpak oder Snap | |
| Spiel und Proton-Version | |
| DLSS-Version vorher / nachher | |

| Schritt | Klappt? | Was war anders? |
|---|---|---|
| 1 Installieren | | |
| 2 Unverändert starten | | |
| 3 Version wählen | | |
| 4 Aktivieren und eintragen | | |
| 5 Version im Spiel | | |
| 6 Letzter Lauf | | |
| 7 Original zurück | | |
| 8 Entfernen | | |
