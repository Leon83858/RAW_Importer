# RAW Importer – Synthetische Import-Benchmarks (Zyklus 7)

Dieses Dokument ersetzt für den aktuellen Stand die Beschreibung in
[Zyklus 06/BENCHMARKING.md](../Zyklus%2006/BENCHMARKING.md). Diese ältere Datei
bleibt als historischer Stand unverändert.

## Harness

`crates/core/examples/performance.rs` erzeugt synthetische Quelldateien und
importiert sie über die echte `ImportSession`, also mit Scan, Journal,
Temp-Datei, `sync_all`, No-Replace-Rename, Verzeichnis-Sync und History. Die
Integritätsmechanismen werden für Messungen weder umgangen noch abgeschwächt.
Alle Dateien liegen unter einem frischen System-Temp-Verzeichnis, das beim
Beenden entfernt wird.

Aufruf aus dem Repository-Root:

```sh
cargo run --release -p raw-importer-core --example performance -- \
  --workload small --workers 1,2,4,8 --repeat 5 \
  --history-rows 1000,10000 --sync-probe 200
```

| Option | Bedeutung |
|---|---|
| `--workload` | `small` (1.000 × 64 B, 5 Wdh.), `many-small` (10.000 × 64 B, 3 Wdh.), `mixed` (400 Dateien, zyklisch 64 B / 16 KiB / 512 KiB / 4 MiB, ≈ 452 MiB, 5 Wdh.), `large` (4 × 256 MiB, 3 Wdh.) |
| `--files`, `--bytes-per-file` | eigene Last (`custom`) |
| `--workers` | Liste von Worker-Zahlen (1–8) |
| `--repeat`, `--warmup` | gemessene Wiederholungen und verworfene Aufwärmrunden (Standard 1) |
| `--history-rows` | separater transaktionaler History-Write mit N Dateizeilen |
| `--sync-probe N` | misst die gleichen std-Durability-Aufrufe wie der Importer, isoliert und N-mal |

Ausgabe: eine `CSV,…`-Zeile pro Lauf (Scan, Vorbereitung, Transfer,
Finalisierung, Gesamt in ms) sowie je Worker-Zahl Median, Minimum, Maximum,
Mittelwert, Stichproben-Standardabweichung und Durchsatz (Dateien/s und MB/s
auf Basis des Transfer-Medians, dezimale MB). Die Runden laufen über die
Worker-Zahlen verschränkt, damit langsame Drift (Wärme, Hintergrund-I/O) nicht
eine Worker-Zahl allein trifft.

**Grenzen:** Die Quell-Fixture wird unmittelbar vorher geschrieben und liegt
meist im Page Cache. „Transfer“ misst daher Schreiben und Syncs am Ziel, nicht
das Lesen von einer Speicherkarte. Payloads sind wiederholte Bytes, keine
Kamera-RAW-Dateien. Liegt `TMPDIR` auf tmpfs, sind Sync-Zeiten bedeutungslos.
Jede Messung nutzt eine frische History-Datenbank; Abfragen gegen eine große
bestehende History werden nicht gemessen.

## Messumgebung

GitHub-Actions-Workflow `.github/workflows/benchmark.yml`, Lauf
[48563151024](https://github.com/Leon83858/RAW_Importer/actions/runs/48563151024)
auf Commit `1ff5197`, alle drei Jobs erfolgreich: `ubuntu-latest`
(linux/x86_64), `macos-latest` (macos/aarch64), `windows-latest`
(windows/x86_64). Das sind virtualisierte, geteilte Runner. Die Zahlen sind
**innerhalb eines Laufs** zwischen Lasten und Worker-Zahlen vergleichbar, aber
nicht mit lokaler Hardware oder anderen Läufen. Die Rohdaten (CSV je Lauf)
stehen im Job-Log.

## Ergebnisse (Median Transferzeit, ms)

### small – 1.000 × 64 B, 5 Wiederholungen

| Worker | Linux | macOS | Windows |
|---:|---:|---:|---:|
| 1 | 1.534 | 3.644 | 17.375 |
| 2 | 1.228 | 2.910 | 13.816 |
| 4 | 818 | 2.956 | 23.330 |
| 8 | 717 | 3.097 | 23.892 |

Durchsatz bei 4 Workern: Linux 1.223, macOS 338, Windows 43 Dateien/s.
Finalisierung (Median, 4 Worker): Linux ≈ 7 ms, macOS ≈ 9 ms, Windows ≈ 45 ms.

### many-small – 10.000 × 64 B, 3 Wiederholungen, ohne Aufwärmrunde

| Worker | Linux | macOS | Windows |
|---:|---:|---:|---:|
| 1 | 11.082 | 31.180 | 179.721 |
| 4 | 5.090 | 34.179 | 237.862 |
| 8 | 5.241 | 29.731 | 243.512 |

### mixed – 400 Dateien, ≈ 452 MiB, 5 Wiederholungen

| Worker | Linux | macOS | Windows |
|---:|---:|---:|---:|
| 1 | 3.866 (122 MB/s) | 2.469 (192 MB/s) | 9.582 (49 MB/s) |
| 2 | 4.007 | 1.819 (260 MB/s) | 10.440 |
| 4 | 4.121 | 1.801 (263 MB/s) | 14.053 |
| 8 | 3.468 (137 MB/s) | 1.881 | 15.148 (31 MB/s) |

### large – 4 × 256 MiB, 3 Wiederholungen

| Worker | Linux | macOS | Windows |
|---:|---:|---:|---:|
| 1 | 4.533 (237 MB/s) | 822 (1.306 MB/s) | 6.496 (165 MB/s) |
| 4 | 4.281 (251 MB/s) | 790 (1.359 MB/s) | 6.293 (171 MB/s) |
| 8 | 4.982 (216 MB/s) | 582 (1.844 MB/s) | 6.249 (172 MB/s) |

### Separater History-Write (eine Session, N Dateizeilen, 5 Wiederholungen)

| Zeilen | Linux | macOS | Windows |
|---:|---:|---:|---:|
| 1.000 | 6,3 | 13,3 | 36,9 |
| 10.000 | 65,5 | 78,1 | 131,7 |

### Durability-Probe (200 Aufrufe je Art, Median ms pro Aufruf)

| Aufruf | Linux | macOS | Windows |
|---|---:|---:|---:|
| `File::sync_all` (Datei) | 0,239 | 0,723 | 5,085 |
| Verzeichnis-`sync_all` | 0,005 | 0,029 | n/a (no-op) |
| Journal `sync_data` | 0,176 | 0,474 | 3,360 |

## Auswertung der auffälligen Transferzeit

Pro importierter Datei laufen mindestens ein `sync_all` auf der Temp-Datei, ein
Verzeichnis-Sync (Unix) und zwei Journal-`sync_data` (FileStarted und
FileFinished). Mit den Probe-Medianen ergeben sich als reine Sync-Kosten pro
Datei:

| Plattform | Sync-Summe pro Datei | Transfer pro Datei (small, 1 Worker) | Anteil |
|---|---:|---:|---:|
| Linux | ≈ 0,6 ms | 1,53 ms | ≈ 39 % |
| macOS-Runner | ≈ 1,7 ms | 3,64 ms | ≈ 47 % |
| Windows | ≈ 11,8 ms | 17,38 ms | ≈ 68 % |

Befunde:

1. **Bei kleinen Dateien dominieren die Durability-Syncs die Transferzeit.**
   Der Datendurchsatz spielt praktisch keine Rolle; bei 64-Byte-Dateien liegt er
   bei höchstens ≈ 0,13 MB/s, bei großen Dateien bei 165–1.844 MB/s.
2. **Über 2 Worker hinaus helfen mehr Worker bei kleinen Dateien nicht oder
   schaden.** Von 1 auf 2 Worker verbessert sich `small` auf macOS und Windows
   um je ≈ 20 % (3,64 → 2,91 s bzw. 17,4 → 13,8 s). Darüber bleibt macOS bei
   ≈ 3 s, und `many-small` verbessert sich nicht. Windows wird ab 4 Workern
   langsamer: 23,3–23,9 s statt 13,8 s. Die Syncs serialisieren also: über das gemeinsame Journal
   und auf Windows offenbar zusätzlich durch Konkurrenz bei
   `FlushFileBuffers`. Nur Linux skaliert bis 4 Worker
   (`many-small`: 11,1 s → 5,1 s).
3. **Bei großen Dateien dominiert der Datendurchsatz.** Auf macOS bringt
   erst die Stufe mit 8 Workern einen Gewinn (822 → 790 → 582 ms). Windows
   bleibt neutral (6,5 → 6,2 s). Linux ist mit 8 Workern ≈ 10 % langsamer
   (4,53 → 4,98 s).
4. **Die 14,5 ms pro Datei aus Zyklus 6 (Apple M4, lokal) sind plausibel,
   aber nicht abschließend belegt.** Auf echter Apple-Hardware ist
   `F_FULLFSYNC` (von Rust für `sync_all`/`sync_data` auf Apple-Plattformen
   verwendet) typischerweise deutlich teurer als im virtualisierten Runner, wo
   die Probe nur 0,5–0,7 ms misst. Mit vier vollen Flushes pro Datei (Datei, Verzeichnis, 2× Journal; auch der
   Verzeichnis-Sync nutzt auf macOS `File::sync_all`) ergäbe
   sich ein Wert in dieser Größenordnung. **Nachweis offen:** Die Probe muss
   einmal lokal auf dem M4 laufen:

   ```sh
   cargo run --release -p raw-importer-core --example performance -- \
     --workload small --workers 1,4 --repeat 5 --sync-probe 200
   ```

## Konsequenz

Es wurde **keine Optimierung** vorgenommen. Jede Verbesserung bei kleinen
Dateien müsste die Zahl oder Serialisierung der Durability-Syncs ändern, etwa
durch Gruppen-Commit der Journal-Einträge. Das berührt die Recovery-Garantien
und darf erst nach lokalem Nachweis auf Apple-Hardware und mit eigenen
Crash-/Recovery-Tests umgesetzt werden. Der Befund ist als offene P2-Maßnahme
im [Abschlussbericht](./CYCLE_7_REPORT.md) geführt.
