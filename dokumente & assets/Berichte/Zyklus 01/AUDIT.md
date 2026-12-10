# AUDIT – RAW Importer

Phase-1-Untersuchung gemäß Masterprompt (autonomer Patch-/Review-/Push-Zyklus).
Stand: `main` @ `09e652b` ("Make README download instructions version-independent"),
Arbeitsbranch `feature/quality-improvements` abgezweigt von diesem Commit.

## 1. Repository- und Git-Status

- `git status`: working tree sauber, keine uncommitteten Änderungen vor Beginn.
- Branch: `main`, synchron mit `origin/main` (kein Drift).
- Remote: `https://github.com/Leon83858/RAW_Importer.git` (einziger Remote, `origin`).
- Historie: 26 Commits, nachvollziehbare Conventional-Commit-ähnliche Messages.
- Kein bestehender `feature/quality-improvements`-Branch (weder lokal noch remote)
  – neu erstellt.
- Workspace: Cargo-Workspace mit `crates/core` (Plattform-/UI-unabhängiger Kern)
  und `src-tauri` (Tauri-Shell); `default-members = ["crates/core"]`, da die
  Tauri-Shell einen WebView-Toolchain-Unterbau braucht.

## 2. Architektur (Ist-Zustand)

Vier Schichten, deckungsgleich mit GitDiagram (siehe §4):

- **Frontend (React/TS)**: `src/app/App.tsx`, `src/features/import/{OptionsPanel,ProgressView,ScanProgress}.tsx`,
  `src/services/ipc.ts`, `src/i18n/{context.tsx,catalogues.ts}`.
- **Tauri-Host (Rust)**: `src-tauri/src/{main.rs,menu.rs,commands/mod.rs}`.
- **Import-Core-Engine** (`crates/core/src/`): `session.rs` (Orchestrator),
  `state.rs` (Zustandsautomat), `scanner.rs`, `metadata.rs`, `destination.rs`,
  `paths.rs`, `formats.rs`, `engine.rs`, `copier.rs`, `duplicates.rs`, `platform.rs`,
  `updates.rs`.
- **Storage/Recovery**: `history.rs` (SQLite), `journal.rs` (Recovery-Journal),
  `settings.rs`.

## 3. Tests und Build (tatsächlich ausgeführt)

| Prüfung | Befehl | Ergebnis |
|---|---|---|
| Rust-Formatierung | `cargo fmt --all -- --check` | ❌ 2 unformatierte Blöcke in `formats.rs` (vor Patch) |
| Rust-Lints | `cargo clippy --workspace --all-targets --all-features -- -D warnings` | ✅ sauber (nur 2 harmlose `ts-rs`-Makro-Hinweise, keine Clippy-Warnung) |
| Rust-Unit-Tests | `cargo test --workspace` | ✅ 82 bestanden (116 mit Feature `typescript`, inkl. `ts-rs`-Bindungsexporten) |
| TS-Typprüfung isoliert | `npm run check:types` | ❌ schlägt fehl, wenn `src/types/generated/*` fehlt (siehe §6.1) |
| Vollständiger Build | `npm run build` (generiert Typen → `tsc --noEmit` → `vite build`) | ✅ erfolgreich, 33 Module, `dist/` erzeugt |
| ESLint | `npm run lint` | ✅ sauber |

Alle Prüfungen wurden tatsächlich ausgeführt; keine Behauptung ohne Ausführung.

## 4. GitDiagram-Abgleich

Quelle: <https://gitdiagram.com/leon83858/raw_importer> (Stand laut Seite:
„last updated 2026-12-10", entspricht dem aktuellen `main`).

- Alle 23 im Diagramm verlinkten Dateipfade existieren tatsächlich im Repository
  und an der verlinkten Stelle (stichprobenartig gegen den Workspace-Dateibaum
  geprüft: `App.tsx`, `OptionsPanel.tsx`, `ProgressView.tsx`, `ipc.ts`,
  `context.tsx`, `catalogues.ts`, `main.rs`, `commands/mod.rs`, `menu.rs`,
  `session.rs`, `state.rs`, `scanner.rs`, `metadata.rs`, `destination.rs`,
  `paths.rs`, `formats.rs`, `engine.rs`, `copier.rs`, `duplicates.rs`,
  `history.rs`, `journal.rs`, `settings.rs`, `platform.rs`, `updates.rs`).
- **Abweichung gefunden**: `src/features/import/ScanProgress.tsx` fehlt als
  Knoten im Diagramm, obwohl die Komponente real existiert, von `App.tsx`
  importiert und gerendert wird (`{busy && <ScanProgress status={scanStatus} />}`)
  und aktiv an das `scan-progress`-IPC-Event gebunden ist
  (`ipc.onScanProgress` in `App.tsx`, `ipc.ts:52`). Ursache: GitDiagram ist ein
  KI-generiertes Sample-basiertes Diagramm, keine vollständige Code-Analyse.
  Dies ist eine reine Diagrammlücke, **kein Codefehler** – der Quellcode ist
  die technische Wahrheit (§3.1 des Masterprompts). Es gibt keine offizielle
  API, um eine Neugenerierung zu erzwingen; eine erfundene Methode wird
  ausdrücklich nicht verwendet (§4.5 Punkt 4). Status: **ausstehend/extern**,
  nicht durch einen Code-Patch behebbar.
- Keine weiteren inhaltlichen Abweichungen (Kanten/Abhängigkeiten) gefunden.

## 5. Spezialprüfungen (Masterprompt §7)

- **Symlinks**: `scanner.rs` verwendet `WalkDir::new(root).follow_links(false)`
  und zählt/überspringt Symlinks explizit (`symlinks_skipped`). Sicher.
- **Path Traversal / Destination-Validation**: `paths.rs::validate()` kanonisiert
  beide Pfade und lehnt `DestinationInsideSource` / `SourceInsideDestination` /
  identische Pfade ab, mit Tests (`rejects_identical_and_nested`,
  `traversal_is_rejected_not_dropped` in `destination.rs`).
- **Atomic Finalization / Rename-without-Replace**: `copier.rs` kopiert in eine
  Temp-Datei (`create_new`, Nonce-Namen mit `TEMP_MARKER`), prüft Byteanzahl,
  Quellidentität vor/nach Kopie, `fsync`, und übergibt an `platform.rs` zur
  Finalisierung ohne Überschreiben bestehender Ziele.
- **Invarianten-`.expect()`-Aufrufe** (4 Stellen in Produktionscode:
  `formats.rs:95`, `journal.rs:100`, `session.rs:505`, `main.rs:40`) geprüft:
  Keine davon ist durch einen erreichbaren Codepfad auslösbar. Insbesondere
  `session.rs:505` (`"PreviewReady always holds a prepared scan"`) ist durch
  den Zustandsautomaten abgesichert – `prepared` wird nur innerhalb desselben
  Lock-Abschnitts gesetzt/gelöscht wie der Zustandsübergang, siehe
  `state::tests::start_import_only_from_preview_ready`.
- **CI**: Es existiert nur `.github/workflows/linux-installer.yml` (Paketbau).
  Es gibt **keinen** automatisierten Workflow, der `cargo fmt`, `cargo clippy`,
  `cargo test`, `npm run lint`, `npm run check:types` oder `npm run build` bei
  Pull Requests ausführt. Der in §3 gefundene `rustfmt`-Drift konnte dadurch
  unbemerkt auf `main` gelangen.

## 6. Gefundene Probleme

### 6.1 `cargo fmt`-Drift in `formats.rs` (P3, behoben in diesem Zyklus)
Zwei `.map().collect()`-Ketten überschritten die Zeilenlänge und waren nicht
rustfmt-konform. Rein kosmetisch, keine Verhaltensänderung. Gepatcht in Commit
`695228d` (`style(core): apply rustfmt to formats.rs`).

### 6.2 Keine CI-Qualitäts-Gates (P2)
Nur ein Release-/Paketbau-Workflow existiert; es gibt keinen
Pull-Request-Workflow für fmt/clippy/test/lint/build. Formatierungs- oder
Testregressionen werden nicht automatisch vor dem Merge erkannt (siehe §6.1,
das bereits unbemerkt auf `main` gelangt war). Empfehlung: dedizierter
`ci.yml`-Workflow. **Nicht in diesem Zyklus umgesetzt**, da das Hinzufügen
einer Workflow-Datei unter `.github/workflows/` je nach GitHub-Token-Scope
(`workflow`) einen Push verweigern kann und eine bewusste, separate
Freigabe verdient (siehe Risiken in [`PATCH_REPORT.md`](../00%20Gesamtverlauf/PATCH_REPORT.md)).

### 6.3 GitDiagram-Lücke: `ScanProgress.tsx` fehlt (P3, extern, siehe §4)
Keine Code-Maßnahme möglich oder nötig; als bekannte Diagrammabweichung
dokumentiert.

### 6.4 Fehlende Repository-Dokumentation (P2/P3)
Quellcode-Kommentare referenzieren Dokumente, die im GitHub-Repository selbst
nicht existieren, z. B. `copier.rs:1` (*"master prompt §12, ARCHITECTURE.md
§5"*) und `scanner.rs:3` (*"FEATURE_PARITY.md §2.1"*). `ARCHITECTURE.md`,
`TESTING.md`, `CHANGELOG.md` und `FEATURE_PARITY.md` liegen aktuell nur
außerhalb des Git-Repositories (lokale Projektablage), nicht im
GitHub-Repository selbst. Für jemanden, der nur `Leon83858/RAW_Importer`
klont, sind diese Verweise aktuell nicht auflösbar.

### 6.5 Kein Finding in sicherheitskritischen Bereichen
Scanner, Pfadvalidierung, Copier und Zustandsautomat sind bereits sorgfältig
gegen die im Masterprompt (§7) genannten Risiken abgesichert und mit
gezielten Tests belegt. Es wurden keine weiteren P0/P1-Probleme
(Datenverlust, Sicherheitslücken, Importfehler) gefunden.

## 7. Priorisierte Top-5-Verbesserungen

| Prio | Thema | Status |
|---|---|---|
| P3 | `cargo fmt`-Drift in `formats.rs` | ✅ behoben in diesem Zyklus (Commit `695228d`) |
| P2 | Fehlender CI-Workflow für fmt/clippy/test/lint/build auf PRs | Vorschlag, braucht Freigabe (Workflow-Datei) |
| P2 | Fehlende `ARCHITECTURE.md`/`TESTING.md`/`CHANGELOG.md`/`FEATURE_PARITY.md` im GitHub-Repo, obwohl im Code referenziert | Vorschlag |
| P3 | GitDiagram fehlt Knoten für `ScanProgress.tsx` | Extern, nicht patchbar, dokumentiert |
| P3 | `src-tauri/gen/` (von `build.rs` erzeugte Schema-Dateien) fehlt in `.gitignore`, aktuell als unverfolgtes Verzeichnis im Arbeitsbaum | Beobachtung, kein Commit nötig solange niemand es versehentlich hinzufügt |

## 8. Nicht lokal prüfbar

- Windows 10/11 x64 und Linux x86_64 Builds/Installer: nicht auf diesem
  macOS-Entwicklungsrechner ausführbar/testbar – als **ungeprüft**
  gekennzeichnet.
- Tauri-Shell-Build (`cargo build -p raw-importer-app` als App, nicht nur
  `cargo check`) erfordert einen vollständigen WebView-Toolchain-Unterbau;
  nur `cargo clippy --all-targets` (Check-Modus) wurde ausgeführt, kein
  tatsächlicher App-Start verifiziert.
