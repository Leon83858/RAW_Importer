# Zyklus 5 – UX, Performance und End-to-End-Audit

## Stand und Umfang

- Geprüfter Branch: `feature/quality-improvements`
- Ausgangs-Commit: `c4a89525e74d1a8c25a3061e3d166e231bda921c`
- Worktree vor dem Audit: sauber; `main` wurde nicht verändert.
- Gelesene Vorberichte: [`PATCH_REPORT.md`](../00%20Gesamtverlauf/PATCH_REPORT.md)
  vollständig sowie [`CYCLE_4_REPORT.md`](../Zyklus%2004/CYCLE_4_REPORT.md)
  vollständig.
- Geprüfte Bereiche: React-Oberfläche, Settings- und IPC-Persistenz, CSS und
  Motion-Einstellungen, alle fünf Sprachenkataloge, Rust-Import-/History-
  Ausführung, vorhandene Tests und CI.

Die Oberfläche besteht derzeit aus einem dreistufigen Import-Assistenten
(Einrichtung, Vorschau, Import) mit zwei eigenen Dialogen. Eine
History-/Protokollansicht gibt es nicht. Alle fünf Sprachen besitzen einen
typisierten Katalog; `nlBE` erbt bewusst von `nl` und überschreibt die
belgisch-niederländischen Formulierungen.

## Priorisierte Befunde

| Priorität | Befund | Beleg / Auswirkung |
|---|---|---|
| P1 | Kontrastfehler im dunklen Design | Weiße Beschriftung auf `--leaf: #4c9c7c` erreicht nur **3,31:1**; betroffen sind unter anderem Primärbutton, ausgewählte Format-Chips und der aktuelle Step. Das unterschreitet 4,5:1 für normalen Text nach WCAG AA. `--leaf-dark: #3d8668` auf `--accent-soft: #22362c` erreicht nur **2,95:1**. |
| P1 | Dialoge halten den Tastaturfokus nicht modal | Settings- und Update-Dialoge verwenden `<section role="dialog" aria-modal="true">`, haben aber keinen initialen Fokus, keinen Fokus-Trap, keine Escape-Behandlung und keine Rückgabe des Fokus. Tastaturfokus kann hinter einem als modal markierten Dialog landen. |
| P2 | Einstellungen werden uneinheitlich persistiert | Sprach-/Theme-Einstellungen speichern sofort. Änderungen aus `OptionsPanel` aktualisieren nur React-State und werden erst beim anschließenden `scan()` gespeichert; Schließen vor dem Scan verliert sie. `changeUi` behandelt Save-/`apply_ui`-Fehler nicht und kann dadurch Ablehnungen unbemerkt lassen. |
| P2 | Keine vollständige Motion-Präferenz | Es gibt nur Progress-/Toggle-Transitions und eine Scan-Keyframe-Animation. `prefers-reduced-motion` greift nur bei diesen Selektoren; eine dauerhafte App-Einstellung für Animationen fehlt. Dialog-/Ansichtsübergänge haben kein gemeinsames Motion-System. |
| P2 | Scan-Live-Region kann zu häufig sprechen | `ScanProgress` setzt den gesamten Zählertext als `role="status" aria-live="polite"`. Backend-Scanmeldungen sind auf höchstens 10 Hz begrenzt; damit können Screenreader trotzdem unnötig häufig wechselnde Zähler ansagen. Der Import-Progressbar selbst ist dagegen nicht als Live-Region markiert. |
| P2 | Kein Audio-Feedback | Es existieren weder Audio-Dateien noch Audio-Code oder Soundeinstellungen. |
| P2 | Keine Frontend-/E2E-Testinfrastruktur | `package.json` enthält keinen Test-Runner, es gibt kein `tests`-/`e2e`-Verzeichnis und keine Playwright-/Tauri-Driver-Abhängigkeit. Die Oberfläche ruft Tauri-IPC direkt auf; ein Browser allein stellt diese Befehle nicht bereit. |
| P3 | Responsive-Layout nur begrenzt relevant für das Desktop-Fenster | Tauri setzt `minWidth: 900`; damit ist der `max-width: 760px`-Mobile-Zweig im normalen App-Fenster nicht erreichbar. Das Layout bleibt bei der Mindestgröße jedoch in den geprüften Grid-/Flex-Regeln. |
| Positiv | Große Listen sind im DOM begrenzt | Vorschau rendert höchstens 200 Einträge, Fehlerliste höchstens 50. Der Core begrenzt Auto-Parallelität auf zwei Worker und manuelle Parallelität auf acht; Import-Fortschritt wird auf höchstens 10 Hz gedrosselt. |
| Positiv | Kataloge und Statusgrundlagen | `Messages` verlangt alle Texte in jedem Katalog; `nlBE` erbt absichtlich von `nl`. Locale-abhängige Zahlen-/Datumsformatierung wird eingesetzt. Progress-ARIA-Werte werden begrenzt bzw. bei unbekanntem Scan-Total ausgelassen. |

## Baseline-Prüfungen

Ausgeführt vor Produktänderungen:

| Prüfung | Ergebnis |
|---|---|
| `cargo test --workspace --all-features` | 145 bestanden; 3,70 s gemessene Prozesszeit, 129.122.304 Byte maximaler RSS des Testlaufs |
| `cargo fmt --all -- --check` | bestanden |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | bestanden; bestehende harmlose `ts-rs`-Warnung zum Parsen von `serde(transparent)` |
| `npm run lint` | bestanden |
| `npm run build` | bestanden; 3,50 s gemessen, inkl. Typgenerierung, TypeScript und Vite |

## Performance-Baseline

Ein isoliertes Release-Harness rief den vorhandenen Core-Importpfad auf
macOS mit temporären Testdaten auf. Die Payloads bestanden aus wiederholten
Bytes, nicht aus echten Kamera-RAW-Dateien; alle Dateien wurden tatsächlich
kopiert und finalisiert. Zeiten sind Messwerte dieser lokalen Maschine und
keine allgemeine Leistungszusage.

| Szenario | Daten / Parallelität | Setup | Transfer | History |
|---|---:|---:|---:|---:|
| 1.000 kleine Dateien | 64 B je Datei, 4 Worker | 65 ms | 6.453 ms | 5 ms |
| 10.000 kleine Dateien | 64 B je Datei, 4 Worker | 787 ms | 65.390 ms | 57 ms |
| Große Dateien | 3 × 32 MiB synthetische `.arw`, 2 Worker | 20 ms | 77 ms | <1 ms |
| Gemischt | 1.000 × 64 B + 4 × 2 MiB, 4 Worker | 70 ms | 6.715 ms | 10 ms |
| Parallele I/O | 128 × 256 KiB, 8 Worker | 23 ms | 808 ms | 1 ms |
| Große History | 10.000 Session- und 10.000 File-Zeilen | Seed: 4.230 ms | – | 1.000 Sessions lesen: 1 ms; Dateien einer Session: <1 ms |

Der gesamte Harness-Lauf dauerte 86,63 s und erreichte 60.735.488 Byte
maximalen RSS. `time -l` meldete 0,98 s User- und 21,98 s System-CPU-Zeit.
Das 10.000-Dateien-Szenario skaliert nahezu linear zum 1.000-Dateien-
Szenario und ist der deutlichste gemessene Engpass. Der Kopierpfad synchronisiert
Datei und Zielverzeichnis pro Datei; diese Kosten schützen die bestehende
Crash-/Finalisierungssemantik. Es wird deshalb keine Performance-Änderung
vorgeschlagen, die diese Integritätsgarantie lockert. Die große-Datei-Zeit
ist wegen synthetischer Daten, lokaler Dateisystem-Caches und fehlender
echter Kamera-RAW-Workloads nicht repräsentativ für externe Speicherkarten.

Eine große History-Liste wurde im Core gemessen; eine UI-History existiert
nicht. UI-Renderlatenz, Speicher des laufenden Tauri-WebView und physische
Karten-/SSD-Leistung wurden nicht gemessen.

## E2E-Einschränkung und Alternative

Ein vollständiger Desktop-E2E-Lauf ist mit dem vorhandenen Repository nicht
reproduzierbar: Es gibt keinen Browser-Test-Runner, keinen IPC-Mock und kein
Tauri-WebView-Automation-Setup. Ein Vite-Browserlauf allein kann die direkten
`invoke`-/Event-Aufrufe nicht ausführen. Deshalb wird kein manueller oder
E2E-Test behauptet. Als reproduzierbare Alternative dienen Core-Tests mit
temporären Fixtures, Settings-/Persistenztests, TypeScript-/Lint-/Build-
Checks und die bereits vorhandenen Import-/Recovery-Regressionstests. Ein
späteres E2E-Setup muss Tauri-IPC kontrolliert simulieren oder die App in
einem echten WebView starten, ohne reale Datenträger zu verändern.

## Priorisierung und erste Patch-Reihenfolge

1. **P1, risikoarm:** Dunkle Accent-Farben trennen in kontraststarke
   Beschriftungsfarben und barrierefreie Control-Hintergründe; gemessene
   Kontrastwerte erneut prüfen.
2. **P1:** Fokusführung, Escape und Fokus-Rückgabe für beide Dialoge
   korrigieren.
3. **P2:** Dauerhafte Animationseinstellung integrieren; OS-Reduktion muss
   Vorrang behalten und alle nicht essenziellen Animationen sofort abstellen.
4. **P2:** Scan-Zähler von der häufig aktualisierten Live-Region trennen und
   nur relevante Phasenwechsel ansagen.
5. **P2:** Options-Einstellungen zuverlässig persistieren und Fehler sichtbar
   melden.
6. **P2:** Optionales lokales Audio nur nach Prüfung des Session-Endzustands,
   mit persistenter Ein-/Ausgabe, Lautstärke, Vorschau und Deduplizierung.
7. Audio-/Dialog-/Motion-Änderungen in den vorhandenen fünf Katalogen
   abgleichen; Tests und CI für jeden Patch durchlaufen lassen.

Die zuerst umzusetzende Änderung ist der messbare P1-Kontrastfehler. Keine
Architekturänderung ist für diese Korrektur erforderlich; GitDiagram wird
nicht als Feature-Branch-verifiziert ausgegeben.
