# Linux DLSS Manager · Recherche für die Rust-Desktop-App

Stand 30.12.2026 · Untersucht wurde `master` bei `99cbc5b`. Dieser Bericht beschreibt die Machbarkeit. Hardwareangaben stammen von NVIDIA, Mesa oder den verlinkten Projekten. Eigene GPU- oder Spieletests stehen aus.

**Empfehlung** — Eine native Rust-App mit einer Spielebibliothek, Profilen, Versionsvergleich, Systemdiagnose und Wiederherstellung. Pro Spiel soll man sehen, welche Version das Spiel mitbringt, was das Profil anfordert und was beim letzten Lauf nachweislich aktiv war. Für Spiele ohne eigene Frame Generation gibt es eigenständige Vulkan-Lösungen. Für jedes Verfahren braucht die Oberfläche eigene Voraussetzungen und einen klaren Namen.

## Was heute im Repository steckt

| Bereich | Befund | Konsequenz für die Portierung |
|---|---|---|
| Oberfläche | Seit `5347976` läuft [PySide6](../legacy/dlls_manager/gui/). In der [CI](../.github/workflows/ci.yml) steht noch ein Playwright-Job. | Rust 2024 mit eframe, egui und wgpu für Wayland und X11 wie bei mini.kitbash. Keine WebView, kein Server, kein Python-Hilfsprozess. Beim Umstieg die alten Browser-Schritte und Python-Jobs durch zeitbegrenzte Rust-Tests ersetzen. |
| Bibliothek | Der [Steam-Adapter](../legacy/dlls_manager/discovery/steam.py) lädt über [game_db](../legacy/dlls_manager/game_db.py) Einträge aus `games.json`. | Echte Bibliotheken, App-Manifeste, Proton-Version und Prefix ermitteln. [steamlocate](https://docs.rs/steamlocate/latest/steamlocate/) als Kandidat, zusätzlich Flatpak, mehrere Datenträger und manuelle Pfade testen. Spielregeln separat verwalten. |
| Treiber | [detector.py](../legacy/dlls_manager/detector.py) schließt aus dem Vorhandensein zweier Programme auf Smooth Motion. | Treiberbindung, verwendete Vulkan-Implementierung, GPU und Layer separat ermitteln. |
| Profile | [launch_plan.py](../legacy/dlls_manager/launch_plan.py) erzeugt unter anderem SR/RR-Presets, FG-Override, Smooth Motion und NGX-Optionen. Das gespeicherte `dlss_mode` steuert dort keinen Qualitätsmodus. | Alte JSON-Profile lesend importieren. Modus, Modell, Version und FG-Multiplikator separat abbilden. Freie Startoptionen nur nach Vorschau übernehmen. |
| Katalog | Der [Katalog](../legacy/dlls_manager/dlss_catalog.py) extrahiert drei DLL-Typen. Der [mitgelieferte Stand](../legacy/dlss_versions.json) endet bei 310.7.0. [NVIDIA](https://github.com/NVIDIA/DLSS/releases) listet 310.9.16 als jüngstes SDK. | Paketversion und tatsächliche Produktversion je Datei erfassen. Verfügbarkeit je Komponente prüfen. Ein SDK-Tag garantiert keine bestimmte DLL im Archiv. |

**Reproduzierter Fehler im Wechsel der DLLs.** Der [Quellpfad](../legacy/dlls_manager/dlss_mutations.py) verweist immer auf Super Resolution. Die Zielsuche akzeptiert auch Frame Generation und erfindet bei fehlendem Treffer einen SR-Pfad. [build_mutation_plan](../legacy/dlls_manager/mutations/base.py) übernimmt dieses Paar. Mit einer synthetischen SR-Datei im Katalog und ausschließlich `nvngx_dlssg.dll` im temporären Spielordner lieferte der Plan den Status `ok` für das Überschreiben der FG-Datei mit SR. Der Test hat den Plan nur gelesen. Bis zur Korrektur bei diesem Fall keinen Tausch anwenden.

## Treiber und Unlocks pro GPU erkennen

1. NVIDIA-Grafikgeräte nach PCI-Adresse erfassen. Unter `/sys/bus/pci/devices/<BDF>/` die Links `driver` und `driver/module` auswerten. Ein Eintrag in `/sys/module` belegt nur das geladene Modul. Mehrere Karten und Hybridgrafik müssen getrennte Ergebnisse liefern.
2. Vulkan-Geräte über PCI-Daten bzw. Geräte-UUID zuordnen. Vulkan-Treiber, Erweiterungen, sichtbare Layer und die tatsächlich vom Spiel verwendete GPU getrennt anzeigen. Die Laufzeitumgebung von Flatpak oder Steam kann von der Host-Sicht abweichen.
3. Je Merkmal Quelle und Zeitpunkt anzeigen. Mögliche Befunde sind „installiert“, „geladen“, „an GPU gebunden“, „angefordert“, „vom Treiber gemeldet“, „gemessen“, „fehlgeschlagen“ und „unbekannt“. Fehlende Leserechte, alte Logs und widersprüchliche Daten bleiben sichtbar.

| Stack | Konkreter Nachweis und Grenze |
|---|---|
| [NVIDIA Open und proprietär](https://download.nvidia.com/XFree86/Linux-x86_64/580.82.09/README/kernel_open.html) | Beide Varianten verwenden `nvidia`. Den laufenden Typ über `/proc/driver/nvidia/version` unterscheiden. `modinfo` beschreibt die installierte Datei. |
| [nvdriver](https://github.com/nvdriver/nvdriver) | Unabhängiger Rust-Kerneltreiber `nvidia_rs` mit NVIDIA-Userspace. Stock-Displaymodule über Bridge und die eigenen Module `nvidia_rs_modeset` und `nvidia_rs_drm` unterscheiden. Ein funktionierendes `nvidia-smi` reicht zur Identifikation nicht aus. Die [Testmatrix](https://github.com/nvdriver/nvdriver/blob/master/docs/PARITY_AND_UNLOCKS.md) umfasst einzelne GPUs und Workloads. CUDA-Erfolg sagt wenig über Proton und DLSS aus. |
| [nvdriver-Optionen](https://github.com/nvdriver/nvdriver/blob/master/docs/MODULE_PARAMETERS.md) | Falls lesbar, die Parameter für Tensor-Durchsatz (`unlock_ada_tensor` bzw. `unlock_tensor_fp32_acc`), NVENC-Sitzungen, Resizable BAR, P2P und den experimentellen Ada-TPC-Versuch anzeigen. Parameterwerte belegen nur die Konfiguration. P2P braucht zwei passende Geräte, NVENC einen eigenen Funktionstest. |
| [Nouveau und Mesa NVK](https://docs.mesa3d.org/drivers/nvk.html) | Kernelbindung und Vulkan-Treiber getrennt melden. Mesa dokumentiert `NVK_EXPERIMENTAL=dlss` für Bibliotheken mit passendem vorkompilierten GPU-Code und zusätzlich `dlss_backwards_compat`. Nur bei passender Mesa-Version im Experimentbereich zeigen. Daraus folgt keine allgemeine FG-, Reflex- oder NGX-Kompatibilität. |
| [Zagitta/gpu-unlock](https://github.com/Zagitta/gpu-unlock) | Eigenständiges Modul vor dem regulären NVIDIA-Treiber. Laut Projekt ist Ampere am besten erprobt, Ada und Turing experimentell, Blackwell nicht unterstützt. Modul, Zielauswahl und letzte [Kernelmeldung](https://github.com/Zagitta/gpu-unlock/blob/main/kernel/gpu_unlock/main.c) des aktuellen Boots je PCI-Adresse prüfen. Nach Suspend kann ein früherer Erfolg überholt sein. Ohne aktuelle Meldung bleibt die Wirkung unbekannt. |

**BF16 ist ein Compute-Thema.** [Ampere](https://docs.nvidia.com/cuda/ampere-tuning-guide/index.html) unterstützt BF16 bereits. Beim Unlock geht es um den Durchsatz bestimmter Tensor-Operationen mit FP32-Akkumulation. Für Turing ist [FP16](https://github.com/nlzy/turing-unlock) relevant. Ein optionaler Vergleich muss Datentyp, Akkumulation, Takt, Leistungsgrenze und identischen Workload dokumentieren. Das Projekt selbst meldet keinen Gaming-Gewinn. Im ersten Release nur lesende Diagnose. Kernel-, Firmware-, Boot- und Taktänderungen gehören nicht in Spielprofile.

## Was sich wie in der NVIDIA-App steuern lässt

Die [Linux-Anleitung von NVIDIA](https://docs.nvidia.com/datacenter/tesla/driver-installation-guide/620/gaming.html), [DXVK-NVAPI](https://github.com/jp7677/dxvk-nvapi) und die [NVAPI-Definitionen](https://github.com/NVIDIA/nvapi/blob/main/NvApiDriverSettings.h) bilden die Grundlage. Ein vorhandener Einstellungsname sagt nur, dass sich ein Wert anfordern lässt. Erst ein Spiel mit passender Integration kann ihn nutzen.

| Funktion | In der App anbieten | Einschränkungen |
|---|---|---|
| Super Resolution / DLAA | Spielstandard, Quality, Balanced, Performance, Ultra Performance, DLAA und benutzerdefinierte Skalierung. Modell separat, etwa J/K/L/M. | [NVIDIA empfiehlt](https://www.nvidia.com/en-us/geforce/news/dlss-4-5-super-resolution-available-now/) M für Performance, L für Ultra Performance und K für die übrigen Modi. Auf RTX 20/30 zuerst K vergleichen, da FP8 fehlt. „Latest“ und eine regelbasierte Empfehlung getrennt behandeln. |
| Ray Reconstruction | Eigene DLL, Modell D/E/F, Modus und Skalierung. | Benötigt Spielintegration. [Preset F kam mit SDK 310.9.1](https://github.com/NVIDIA/DLSS/releases/tag/v310.9.1). |
| DLSS Frame Generation | RTX 40 und neuer mit passendem Spiel. Modell A/B und optional [Performance-Preset C](https://www.nvidia.com/en-us/geforce/news/dlss-4-5-crossout-remastered-modern-warfare-4-frame-gen-beta/) als Testoption. | C wurde als NVIDIA-App-Beta angekündigt. Unter Proton einzeln belegen. Ein FG-Override allein liefert keine Bewegungsvektoren oder neue Engine-Integration. |
| Multi Frame Generation | Auf RTX 50 feste Faktoren bis 6×, dynamisches Maximum und Ziel-FPS als Kandidaten. | [NVIDIA-Funktionsumfang](https://www.nvidia.com/en-us/geforce/news/dlss-4-5-dynamic-multi-frame-generation-6x-mode-released/) und [eingeschränkte dynamische Unterstützung in DXVK-NVAPI](https://github.com/jp7677/dxvk-nvapi/releases) unterscheiden. Streamline und DLSS-Laufzeit mitprüfen. |
| DLSS Neural Rendering und Streamline | Ab DXVK-NVAPI 0.9.3 sind NR- und SL-Overrides benannt. | Erst bei belegter Spielunterstützung aktiv anbieten. Die NR-Mods von Drittanbietern separat führen. |
| Reflex, Raytracing | Reflex-Pfad nach API und Erweiterung auswählen. Opacity Micromaps und Shader Execution Reordering als Kompatibilitätsmerkmale zeigen. | [DXVK-NVAPI 0.9.3](https://github.com/jp7677/dxvk-nvapi/releases/tag/v0.9.3) bietet einen Vulkan-Reflex-Pfad ab R615 bei passender Erweiterung. OMM braucht zusätzlich VKD3D-Proton ab 3.1 und `VK_KHR_opacity_micromap`. Kein pauschales Erzwingen des alten Reflex-Layers. |

**Laufzeit pro Spiel auswählen.** Spieloriginal, festgelegte lokale Version, Upgrade des Proton-Builds oder NVIDIA-NGX-Updater jeweils als eindeutige Quelle wählen. [GE-Proton](https://github.com/GloriousEggroll/proton-ge-custom) und [CachyOS Proton](https://github.com/CachyOS/proton-cachyos) dokumentieren `PROTON_DLSS_UPGRADE` mit Versionswahl. GE nennt zusätzlich `PROTON_ENABLE_NGX_UPDATER` ab R620 und ein separates `PROTON_STREAMLINE_UPGRADE`, das mit OptiScaler kollidiert. Pro installiertem Build prüfen. Keine pauschale Übertragung auf [Valve Proton](https://github.com/ValveSoftware/Proton).

**Wirksamkeit prüfen.** Vorhandene `DXVK_NVAPI_DRS_SETTINGS` mit einzelnen `DXVK_NVAPI_DRS_*`-Variablen abgleichen. Einzelwerte haben Vorrang. NVIDIA dokumentiert unter Proton `DXVK_NVAPI_SET_NGX_DEBUG_OPTIONS=DLSSIndicator=1024,DLSSGIndicator=2` zur Sichtkontrolle. Native Linux-Spiele verwenden eigene `.so`-Bibliotheken und einen anderen Indikator. Sie brauchen eine eigene Erkennung.

## Frame Generation und HDR ohne native Integration

Die Auswahl „Frame Generation“ sollte zuerst die verfügbaren Verfahren erklären. Für jedes Spiel höchstens einen Erzeuger wählen. Wenn das Spiel selbst FG steuert, vor dem Aktivieren eines externen Layers auf das Abschalten im Spiel hinweisen. NVIDIA warnt ausdrücklich vor gleichzeitiger Nutzung von DLSS FG und Smooth Motion.

| Verfahren | Was belegt ist | Empfohlene Einordnung |
|---|---|---|
| [NVIDIA Smooth Motion](https://download.nvidia.com/XFree86/Linux-x86_64/620.85.02/README/nvpresent.html) | Offizieller Vulkan-Layer `VK_LAYER_NV_present` für RTX 40 und neuer. `NVPRESENT_ENABLE_SMOOTH_MOTION=1` erzeugt ein Zwischenbild. | Erste Wahl zum Testen ohne integriertes FG auf passenden Karten. Layer und Log prüfen. |
| [nv-vfg-vk](https://github.com/adds39939/nv-vfg-vk) | Drittanbieter nutzt NVIDIA Video Frame Generation auf fertigen Bildern. Laut Projekt 2× bis 4× auf RTX, unabhängig von der Engine. Etwa ein zusätzliches Spielbild Verzögerung. | Für ältere RTX-Karten besonders interessant. `NV_VFG_VK=1`, Multiplikator und Qualität pro Spiel. `nvvfg doctor` erzeugt ein Testbild und gehört in einen expliziten Funktionstest. |
| [nv-hdr-vk](https://github.com/adds39939/nv-hdr-vk) | Drittanbieter nutzt NVIDIA TrueHDR für SDR → HDR10. Benötigt aktiviertes HDR am Display, z. B. Plasma 6 unter Wayland oder Gamescope mit HDR. Für Proton den Wine-Wayland-Pfad prüfen. | `NV_HDR_VK=1`, Spitzenhelligkeit und Sättigung pro Spiel. `nvhdr doctor` zur Diagnose. Bei bereits nativem HDR die Konvertierung weglassen. |
| [lsfg-vk](https://lsfg-vk.dev/) | GPU-übergreifende Vulkan-Interpolation über Lossless Scaling. | Optionaler externer Anbieter, getrennte Versions- und Lizenzprüfung. |
| [OptiScaler](https://github.com/optiscaler/OptiScaler) | Kann bei vorhandener Upscaler-Integration zwischen DLSS, FSR und XeSS vermitteln. OptiFG ist ein experimenteller DX12-Pfad. | Separates Mod-Profil für Offline-Spiele. FSR-Interpolation auch als solche ausweisen. |

Für die beiden Projekte von adds39939 nennen die Autoren RTX, Treiber ab 570.190, 580.82 oder 590.44 im jeweiligen Zweig und 64-Bit-Vulkan bzw. Direct3D über Proton. OpenGL und 32-Bit-Spiele sind ausgenommen. NVIDIA-SDK-Bibliotheken haben eigene Lizenzbedingungen. Zunächst vorhandene Installationen ansprechen. Die externe Laufzeit bleibt vom Rust-Programm getrennt.

**Kombination aus VFG und HDR.** Laut [Layer-Dokumentation](https://github.com/adds39939/nv-hdr-vk#with-nv-vfg-vk) ist die Reihenfolge bei zwei einfachen Aktivierungsvariablen unbestimmt. Das Profil muss zuerst Zwischenbilder erzeugen und danach HDR anwenden. Vorhandene Vulkan-Layer erhalten und die Reihenfolge im Log prüfen. Ein in Proton erzwungenes HDR-Angebot allein wandelt kein SDR-Bild um.

## Experimentelle Unlocks für ältere RTX-Karten

| Generation | Im Standardpfad testen | Ausdrücklich experimentell |
|---|---|---|
| RTX 20 · Turing | SR mit K, RR bei Integration, VFG und TrueHDR nach Prüfung | [DLSS Unlocked](https://github.com/ShyVortex/dlss-unlocked) meldet unter anderem FG/MFG für DX12 unter Proton. Die GPU-Kosten können den Nutzen aufheben. Tensor-Diagnose auf FP16 begrenzen. |
| RTX 30 · Ampere | Wie RTX 20, zusätzlich BF16-Diagnose | [dlssg-open](https://github.com/dniminenn/dlssg-open) dokumentiert einen RTX-3080-Test unter Proton und einen separaten nativen Vulkan-Test. [SmoothMotion_sm86_linux](https://github.com/Arny8/SmoothMotion_sm86_linux) nennt RTX 3080 Ti mit 620.73.04. Nach Treiberwechsel neu prüfen. |
| RTX 40 · Ada | Integriertes FG 2× oder Smooth Motion, TrueHDR bei SDR | [DLSS Unlocked](https://github.com/ShyVortex/dlss-unlocked) meldet MFG bis 4×. Spiel, Streamline, Mod und Proton gemeinsam versionieren. |
| RTX 50 · Blackwell | Integriertes FG/MFG, Smooth Motion, TrueHDR | Dynamisches MFG unter Proton je Spiel testen. Keine Freigabe für BF16-Unlock aus dem Ampere-Projekt ableiten. |

Die Angaben zu Mods sind Projektberichte. Für eine Empfehlung braucht es Spielbuild, GPU, Treiber, Runner, Laufzeitversion, funktionierende Rückkehr zum Original und einen erfolgreichen Test. Für geschützte Online-Spiele keine experimentellen Mods oder DLL-Eingriffe anbieten. [OptiScaler warnt vor Sperren](https://github.com/optiscaler/OptiScaler). Die vorhandenen [Anti-Cheat-Regeln](../legacy/anti_cheat_rules.json) decken nur zwei Anbieter ab. Fehlende Treffer beweisen keine Freigabe.

## Versionswechsel nach Profil und gemessener Leistung

**Beispiel für eine RTX 3080.** „Original“ verwendet die Spielversion. „Qualität“ vergleicht bei gleicher Auflösung SR Quality mit K gegen die Vorgabe des Spiels. „Leistung“ vergleicht Performance mit K und M, jeweils zuerst ohne FG. „Flüssiger“ testet auf dem Gewinner zusätzlich VFG 2×, sofern der Funktionstest bestanden ist. „Niedrige Latenz“ lässt externe Interpolation aus und prüft Reflex. Kein Hardware-Unlock wird für ein Profil vorausgesetzt.

1. Pro Installation und Komponente die vorhandenen Dateien rekursiv finden. SR gehört zu `nvngx_dlss.dll`, RR zu `nvngx_dlssd.dll` und FG zu `nvngx_dlssg.dll`. Mehrere Treffer nach Pfad auflösen. Architektur, PE-Produktversion, Quelle und SHA-256 erfassen. [pelite](https://docs.rs/pelite/latest/pelite/) für die PE-Analyse evaluieren. Keine unbekannte DLL zum Prüfen ausführen.
2. Version, Modell, Render-Modus, FG-Verfahren, HDR und Runner in einem Profil speichern. Globale Vorgabe → Spielprofil → einmaliger Vergleich. Bei inkompatiblen Kombinationen den Grund anzeigen. Startoptionen zunächst als Vorschau ausgeben.
3. Vor dem Schreiben gleichartige Quelle und Ziel, vertrauenswürdige Herkunft, Integrität und Spielverzeichnis prüfen. Bei laufendem Spiel, Symlinks aus dem Verzeichnis, fehlender Komponente oder unklarem Ziel stoppen. Originale sichern, jede Datei atomar ersetzen und die Gruppe mit einem persistenten Journal absichern. Bei Absturz wiederherstellen. Hat ein Spielupdate die Datei inzwischen verändert, Wiederherstellung anhalten und Unterschiede zeigen.
4. Zum Vergleich dieselbe Szene, Auflösung, Grafikoptionen, Treiber- und Proton-Version verwenden. Erst aufwärmen, dann mindestens drei Durchläufe pro Variante. Bei DLL-Wechsel das Spiel neu starten. Zuerst eine Komponente variieren. Mit [MangoHud](https://github.com/flightlessmango/MangoHud) Frametimes, FPS und verfügbaren Speicherverbrauch protokollieren. Median der Läufe, 1%-Low, p99-Frametime, Streuung und Abstürze vergleichen.
5. Gerenderte und ausgegebene FPS getrennt ausweisen, wenn die Messquellen das erlauben. Sonst die Messstelle nennen und unbekannte Werte offenlassen. Keine Eingabelatenz aus FPS ableiten. Bildfehler, Ghosting und HUD-Artefakte manuell bewerten. Nur bei reproduzierbarem Vorteil eine Version empfehlen. Nach Spiel-, Treiber- oder Runner-Updates alte Ergebnisse kennzeichnen.

## Reihenfolge für die Umsetzung

1. **Nur lesen.** Rust-Desktop, Systembericht, Steam und manuelle Verzeichnisse, DLL-Inventar. Testfälle ohne GPU, mit mehreren GPUs, `nvidia_rs` samt Bridge, NVK, fehlendem Journal sowie widersprüchlichen Boot- und Resume-Meldungen.
2. **Profile und Rückkehr zum Original.** Startvorschau, DRS, getrennte Versionswahl, Backup und Wiederherstellung. Pflichtfälle für die Tests sind FG allein, mehrere gleichnamige DLLs, Teilfehler beim zweiten Wechsel und ein Spielupdate vor dem Rollback.
3. **Vergleiche und externe Layer.** Messreihen importieren, Smooth Motion, VFG und TrueHDR erkennen, Kombinationen auf echter Hardware prüfen. Heroic, Lutris, Bottles, Faugus und Desktop-Einträge mit den vorhandenen Testfällen portieren.
4. **Experimente.** Mod-Erkennung und Kompatibilitätsberichte pro Spiel. Erst nach realen Tests Profile zur Aktivierung anbieten.

[ProtonForge](https://github.com/theinvisible/proton-forge) ist eine gute Referenz für Proton- und HDR-Einstellungen. [DLSS Updater](https://github.com/Recol/DLSS-Updater) zeigt Bibliothekssuche, Updates und Backups. Der größte zusätzliche Nutzen dieses Projekts liegt in der Verbindung von Treibernachweis, gemessenen Versionsvergleichen und wiederherstellbaren Profilen.
