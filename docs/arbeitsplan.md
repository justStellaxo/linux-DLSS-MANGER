# Arbeitsplan für Version 1 · Ziel 23. Januar 2027

Start am 30. Dezember 2026. Verantwortlich für Implementierung, Dokumentation und reproduzierbare Tests ist die Entwicklung des DLSS Managers. Ein Release erfordert die unten definierten Nachweise. Die Termine sind späteste Meilensteine, frühere Umsetzung ist vorgesehen. Der [Recherchebericht](linux-rtx-recherche.de.md) ist die Funktionsliste. Bei widersprüchlichen Altplänen gilt dieses Dokument.

| Bis | Arbeitspaket | Abnahme |
|---|---|---|
| 30.12. | A · Rust-Desktop auf eframe/egui/wgpu, Datenordner, Seitennavigation, Testablauf, Dokumentation | Eigener Push des Grundgerüsts. Fensterinhalt ohne Grafikkarte testbar. |
| 03.01. | B · Spielebibliothek und Systemdiagnose | Steam inklusive Flatpak und zusätzlicher Bibliotheken, manuelle Verzeichnisse, Heroic, Lutris, Bottles, Faugus und Desktop-Einträge. Getrennte Nachweise je GPU, einschließlich nvdriver, NVIDIA Open, proprietär, Nouveau/NVK, Tensor-Unlocks, NVENC, BAR und P2P. |
| 07.01. | C · Katalog, lokale Dateien, Tausch und Sicherungen | SR, RR und FG unabhängig wählen. PE-Typ, Herkunft und SHA-256 prüfen. Schutz bei Anti-Cheat, Fehlern, Update und Abbruch. Originale wiederherstellbar. |
| 12.01. | D · Profile und Spielstart | Globales Profil, spielbezogene Varianten, Import, Startvorschau, DLAA, SR/RR/FG, MFG dynamisch, NR/SL, NGX, Reflex, OMM/SER, GameMode, MangoHud, Gamescope und HDR. Konflikte erklären. |
| 16.01. | E · Externe Anbieter und Messungen | Smooth Motion, TrueHDR, VFG, LSFG, OptiScaler, DLSS Unlocked, dlssg-open, SM86, NVK. Installationen prüfen und Profile für kompatible externe Anbieter anbieten. MangoHud-Läufe vergleichen. BF16/FP16 getrennt auswerten. |
| 20.01. | F · Integration und Freigabekandidat | Desktop- und CLI-Tests, Paket, Neuinstallation, Update und Wiederherstellung. Hardwareprotokoll für Steam und Proton mit mindestens einer echten RTX-Karte, jeweils mit Spieloriginal und Wechsel. |
| 23.01. | G · Version 1 | Abnahmematrix geprüft, Installationsanleitung aktuell, bekannte Einschränkungen veröffentlicht. Keine offenen Fehler mit Datenverlust, unbemerkter Fehlkonfiguration oder Startblockade im Standardpfad. |

## Regeln für alle Pakete

- Nach jedem abgeschlossenen Paket Tests und Status dokumentieren, committen und auf den aktuellen Zweig pushen. Kein Force-Push. Keine privaten Daten, proprietären DLLs oder lokalen Protokolle einchecken.
- Builds auf dem gemeinsamen Server nach Speicherprüfung mit niedriger Priorität und höchstens drei parallelen Jobs. GitHub-Tests mit Zeitlimit auf Standardrechnern. Bei privatem Projekt nur plattformspezifische Freigabetests nach den Projektregeln. Keine automatischen kostenpflichtigen Läufe.
- Ein gesetzter Parameter ist keine Bestätigung der Wirkung. Treiber-, Firmware-, UEFI-, Takt- und Tensor-Optionen lesend diagnostizieren. Die App läuft ohne Administratorrechte. Externe Mods bleiben eigenständige Installationen. Keine Umgehung von Anti-Cheat.
- Alle Funktionen bekommen einen Status mit Nachweis. Ungeprüfte Hardwarekombinationen bleiben als experimentell gekennzeichnet. Bei fehlender Hardwareabnahme bleibt der Stand Vorabversion. Keine automatisierte Veröffentlichung am Stichtag.
- Referenz für den bisherigen Python-Prototyp und dessen Tests ist Git-Stand `6f2639c`. Der Rust-Desktop ist der einzige Anwendungszweig.
