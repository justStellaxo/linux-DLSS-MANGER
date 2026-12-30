# gpu-unlocker

Rust-Bibliothek für Linux. Sie erkennt je NVIDIA-Karte, welche Unlocks möglich, eingestellt oder nachweislich aktiv sind, und beschreibt Einrichtung und Rückweg als reine Daten. Sie ändert nichts am System, braucht kein Root und kein Netz.

Abgedeckt sind der Tensor-Durchsatz über [gpu-unlock](https://github.com/Zagitta/gpu-unlock) und [turing-unlock](https://github.com/nlzy/turing-unlock), Resizable BAR, P2P zwischen zwei Karten und die Schalter von [nvdriver](https://github.com/nvdriver/nvdriver).

## Einbinden

Als Git-Abhängigkeit mit festem Stand:

```toml
[dependencies]
gpu-unlocker = { git = "https://github.com/justStellaxo/linux-DLSS-MANGER", rev = "<voller Commit-Hash>" }
```

## Beispiel

```rust,no_run
use gpu_unlocker::text::{Lang, Text};
use gpu_unlocker::*;

// Ruft journalctl und nvidia-smi auf, kann einige Sekunden dauern.
let report = scan(&Sources::live());
for card in &report.cards {
    for unlock in &card.unlocks {
        println!("{} {}: {}", card.pci, unlock.id.text(Lang::De), unlock.state.text(Lang::De));
    }
}

let request = PlanRequest {
    action: Action::Enable { trial: true },
    target: PlanTarget::Unlock { pci: "0000:01:00.0".into(), id: UnlockId::GpuUnlock },
    source_dir: "/home/ich/quellen".into(),
};
match plan(&report, &request) {
    Ok(plan) => println!("{}", render_script(&plan, Phase::Apply, Lang::De)),
    Err(error) => eprintln!("{}", error.text(Lang::De)),
}
```

`scan` liest nur, was in `Sources` steht. Für Tests lassen sich die Wurzeln für `/sys`, `/proc` und das übrige Dateisystem umbiegen und die Ausgaben von `journalctl` und `nvidia-smi` als Text vorgeben.

## Zustände

| Zustand | Bedeutung |
|---|---|
| `NotPresent` | nicht vorhanden, bei Resizable BAR: Fenster kleiner als der Grafikspeicher |
| `InstalledNotRequested` | installiert, für diese Karte nicht angefordert |
| `Requested` | eine Einstellung verlangt es, über die Wirkung ist nichts bekannt |
| `Reported` | Kernel oder Treiber melden Erfolg für diesen Start |
| `Measured` | eigene Messung liegt vor, mit Verhältnis und Einstufung |
| `Failed` | fehlgeschlagen, mit Fehlernummer aus dem Protokoll |
| `LostAfterResume` | nach Standby oder Ruhezustand verloren |
| `Unknown` | nicht feststellbar, mit Grund |

P2P gehört zu einem Kartenpaar und hat eigene Zustände: `NotOffered`, `OfferedUnverified`, `Verified`, `DataMismatch`, `Unknown`.

## Was als Nachweis zählt

- Ein gesetzter Parameter ergibt höchstens `Requested`.
- Ist das Kernel-Protokoll nicht lesbar, lautet das Ergebnis `Unknown` und nie „nicht aktiv“.
- Die letzte Meldung je Karte entscheidet. Kommt danach ein Standby ohne neue Meldung, gilt sie nicht mehr.
- `Reported` belegt den Registerzugriff, nicht das Tempo. Das zeigt erst eine Messung, die das aufrufende Programm macht und mit `apply_tensor_measurement` einträgt. Die Grenzen 0,7 und 0,85 sind **nicht kalibriert**.
- `OK` von `nvidia-smi` heißt bei P2P nur „angeboten“. `Verified` gibt es erst nach einem byteweisen Vergleich in beide Richtungen (`apply_p2p_measurement`).
- Messungen aus einem anderen Systemstart oder von vor dem letzten Standby werden abgelehnt.

## Pläne

Ein `Plan` enthält Schritte, Prüfungen und den Rückweg. Ausführen muss ihn das aufrufende Programm oder der Nutzer. Das Feld `proof` sagt, wie gut die Befehle belegt sind:

- `BuiltOnTestMachine` steht nur bei Plänen, die gpu-unlock unter Debian oder Ubuntu bauen. Unter Ubuntu 26.04 mit Kernel 7.0 klappten Download, Prüfsummen, Paketbau und das Übersetzen des Moduls. **Installation, Start, Rückweg und Wirkung sind ungeprüft.**
- Alle anderen Pläne sind `ReadFromUpstreamSources`, also nur gelesen und noch nie ausprobiert.
- Der Bau von turing-unlock scheitert zurzeit, weil eine festgelegte Datei nicht mehr im Archiv von CachyOS liegt (Stand 30.12.2026). Der Plan beginnt deshalb mit einem Hinweis. gpu-unlock deckt dieselben Karten ab.

Nach einem beendeten Probelauf ist das Modul installiert und nirgends eingetragen. `Action::Disable { remove_packages: true }` entfernt dann die Pakete, sonst lautet die Antwort `NothingToDo`.

| Funktion | Zweck |
|---|---|
| `render_script` | ein Abschnitt eines Plans als Skript |
| `verify_steps`, `render_steps` | nur die Prüfungen, auch wenn schon alles eingerichtet ist |
| `render_command` | die Befehlszeile eines einzelnen Schritts |
| `Hurdle::url_for` | Quelle einer Hürde, passend zum Unlock |
| `Unlock::state_text` | Zustand als Satz, bei Resizable BAR mit eigener Formulierung |
| `text::format_bytes` | Größen wie in den übrigen Texten |

Upstream-Stände, Kartentabellen und Befehle stehen gesammelt in `src/upstream.rs`.

Lizenz: MIT. Die Unlock-Module selbst stehen unter GPL-2.0 und sind nicht enthalten.
