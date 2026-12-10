# RAW Importer – Zyklus 7 Audit

**Stand:** 2026-12-10
**Branch:** `feature/quality-improvements`
**Geprüfter HEAD (lokal = remote):** `1cee351b55a5e71e7a8cc50ee72c3035b4d387a2`
**Ergebnis:** Ausgangsaudit abgeschlossen. Vor und während dieses Audits wurden keine Produktdateien, Dependencies oder Git-Referenzen verändert; kein Fetch, kein Commit.

## 1. Repository-Verifikation

| Prüfung | Befund |
|---|---|
| Vorgegebener Arbeitsordner | `/Users/leonpilger/Documents/Apps/Raw_Importer_ Rust/` existiert |
| Git-Repository im Ordner selbst | **Ja, aber falsches Repository:** Dokumentationsrepository, Branch `docs/quality-cycle-3`, **kein Remote**, HEAD `fbd4b68`, untracked `dokumente & Assets/Berichte/`. Wurde nicht verwendet. |
| Anwendungsrepository | `…/Raw_Importer_ Rust/RAW_Importer/` (eigenes `.git`) |
| Remote | `origin https://github.com/Leon83858/RAW_Importer.git` (fetch/push) – entspricht der Vorgabe |
| Branch | `feature/quality-improvements` – entspricht der Vorgabe |
| Worktree | sauber; keine Stashes; ein Worktree |
| Rust-Workspace | `RAW_Importer/Cargo.toml` (Members `crates/core`, `src-tauri`) |
| Tauri-App | `RAW_Importer/src-tauri/` |
| Frontend-`package.json` | `RAW_Importer/package.json` (die `package.json` im äußeren Ordner gehört nicht zur App) |
| Weitere `.git`-Verzeichnisse (nicht verwendet) | `dokumente & Assets/Archiv/rust-rewrite/`, `dokumente & Assets/homebrew-raw-importer/` |

Letzte Commits:

```
1cee351 docs: organize reports by cycle
249bf4c docs: distinguish code head from report commits
2e382a2 docs: verify final Cycle 6 head and CI
645fad6 docs: close out Cycle 6 quality report
f8012c4 perf: add reproducible import benchmark harness
```

**Remote-Synchronität:** Per `git ls-remote` (lesend, ohne Fetch) geprüft: `refs/heads/feature/quality-improvements` = `1cee351…` = lokaler HEAD = lokale Tracking-Ref. Divergenz `0 0`. `main` remote = lokal = `09e652b7655d070cf1c4a187b724782a35f5796b`; der Feature-Branch liegt 32 Commits vor `main`.

**Abgleich mit den Ausgangswerten des Masterprompts:** Code-HEAD `f8012c4` und Berichtspush `645fad6` sind in der Historie enthalten. Danach folgen drei reine Dokumentations-Commits (`2e382a2`, `249bf4c`, `1cee351`). `git diff --stat f8012c4..HEAD` betrifft ausschließlich `README.md` (+1 Zeile) und Dateien unter `dokumente & assets/Berichte/`. **Der Code-Stand ist unverändert `f8012c4`.**

Ein `git fetch` wurde bewusst nicht ausgeführt (siehe §9, Git-Lock-Dateien); `ls-remote` liefert die gleiche Verifikation ohne Schreibzugriff.

## 2. Verfügbarkeit der Zyklusberichte

Die Berichte liegen im Anwendungsrepository unter `dokumente & assets/Berichte/`:

| Bericht | Pfad | Status |
|---|---|---|
| `PATCH_REPORT.md` | `00 Gesamtverlauf/` | vorhanden, gelesen (Zyklen 1–6) |
| Zyklus-1-Audit | `Zyklus 01/AUDIT.md` | vorhanden |
| Zyklus 2 / 3 | nur als Abschnitte in `PATCH_REPORT.md` | keine eigenen Berichtsdateien |
| `CYCLE_4_REPORT.md` | `Zyklus 04/` | vorhanden |
| `CYCLE_5_AUDIT.md`, `CYCLE_5_REPORT.md` | `Zyklus 05/` | vorhanden |
| `CYCLE_6_AUDIT.md`, `CYCLE_6_REPORT.md`, `BENCHMARKING.md` | `Zyklus 06/` | vorhanden, vollständig gelesen |

Es wurden keine Dokumente aus dem äußeren Dokumentationsrepository herangezogen. Die Zyklus-7-Berichte werden konsistent unter `Zyklus 07/` abgelegt.

## 3. Prüfumgebung dieses Audits – wichtige Einschränkung

Die für dieses Audit verfügbare Shell ist **eine Linux-VM (aarch64, Ubuntu-Kernel 6.8) auf Leons Mac**, nicht macOS selbst. In ihr gilt:

- `cargo`, `rustc`, `cargo-audit`: **nicht installiert**
- `node`/`npm`: vorhanden (Linux-Build, nicht die macOS-Node-26-Umgebung aus Zyklus 6)
- `gh`: nicht installiert
- GitHub über HTTPS erreichbar (anonym, lesend)

Folge: **Keine der lokalen Prüfungen (fmt, clippy, test, audit, npm test/lint/build, Benchmark) wurde in diesem Audit erneut ausgeführt.** Alle Testzahlen unten stammen aus den Zyklus-6-Berichten und sind als *übernommen, nicht reproduziert* gekennzeichnet. macOS-spezifische Nachweise (native E2E, `codesign`, `hdiutil`, Gatekeeper, physisches Audio, F_FULLFSYNC-Verhalten) sind aus dieser VM grundsätzlich nicht erbringbar.

## 4. CI-Konfiguration (Ist-Stand)

`.github/workflows/ci.yml` – Trigger: Push auf `main`/`feature/**`, PR auf `main`, manuell.

| Job | Plattform | Inhalt |
|---|---|---|
| `rust-core` | `macos-latest`, `windows-latest` | Clippy + Tests nur für `raw-importer-core` |
| `rust-tauri` | `ubuntu-22.04` | fmt, Workspace-Clippy, Workspace-Tests |
| `frontend` | `ubuntu-latest` | `npm ci`, `npm test`, Lint, Build (inkl. ts-rs-Typgenerierung) |
| `tauri-e2e` | `ubuntu-22.04`, `windows-2022` | nativer Import-Smoke-Test via `tauri-driver 2.0.0` |

`linux-installer.yml`: nur manuell, baut Linux-ZIP, `.deb`, Arch-Paket für x86_64.

Befunde:
- **Kein macOS-E2E-Job.** `e2e/run.mjs` bricht auf macOS ausdrücklich ab („supported on Linux and Windows only“), weil `tauri-driver` WKWebView nicht unterstützt.
- **Kein `cargo audit` in CI.** RustSec-Status ist nur durch manuelle Läufe belegt.
- **Kein `npm audit` in CI.**
- Kein macOS-/Windows-Paketierungsjob; kein Signing-Workflow.
- Letzter dokumentierter CI-Lauf auf Code-HEAD `f8012c4`: Run 48548265843, alle sechs Jobs grün (laut Zyklus-6-Bericht; in diesem Audit nicht erneut abgefragt).

## 5. E2E-Testabdeckung

**Vorhanden (Linux, Windows 2022):** ein Szenario – zwei synthetische `.ARW`-Dateien → echter Debug-Build mit Feature `e2e`, echtes Rust-Backend, Ordnerdialog durch Vite-Mode `e2e` ersetzt → Vorschau → Import → wartet auf `import-state == "Completed"` → prüft Byte-Gleichheit der Zieldateien, Erfolgsanzeige, Existenz von `settings.json`, nicht-leere `history.sqlite` und `recovery-journal.jsonl` → räumt das Temp-Verzeichnis auf.

**Isolation (Code-geprüft):**
- `RAW_IMPORTER_TEST_DATA_DIR` ist im `e2e`-Build Pflicht, muss absolut sein und echt unterhalb des System-Temp-Verzeichnisses liegen (`e2e_data_dir_is_scoped`, mit Unit-Test).
- App-Daten, Settings, Legacy-Settings, History und Journal werden im `e2e`-Build auf dieses Verzeichnis umgelenkt (`app_directories_override`).
- Der Dialog-Ersatz ist an `import.meta.env.MODE === "e2e"` gebunden und damit nur im E2E-Frontend-Build aktiv.
- **Keine zusätzliche Capability:** Es existiert nur `capabilities/default.json` mit `core:default`, `dialog:allow-open`, `opener:allow-open-url`. Das WDIO-Tauri-Execute-Plugin wird nicht verwendet. ✔

**Lücken:**
- macOS nativ: fehlt vollständig.
- `Finalizing` wird nicht explizit beobachtet (nur der Endzustand); History-/Journal-Inhalt wird nur auf „nicht leer“ geprüft, nicht semantisch.
- Kein E2E für Fehlerpfad, Abbruch, bestehende Zieldatei oder Recovery nach Neustart (diese sind auf Core-Ebene getestet, siehe §8).

## 6. Security und Dependencies

**RustSec (laut Zyklus 6, nicht reproduziert):** 517 Crates, 0 Vulnerabilities, **6 Warnungen**: `glib 0.18.5` (unsound, Fix ab 0.20 – Teil des GTK3-Stacks von Tauri 2/wry unter Linux) sowie fünf unmaintained Crates (`chrono`-bezogener Eintrag, `proc-macro-error`, `zbus_names`, `zvariant`, `zvariant_derive`). Die genauen Advisory-IDs und Abhängigkeitspfade sind in den Berichten nicht vollständig aufgeführt und müssen mit `cargo audit` + `cargo tree -i` neu erhoben werden (Phase C).

**npm (laut Zyklus 6):** `npm audit` und `npm audit --omit=dev` jeweils 0 Befunde. Dependencies: Tauri `~2.12.4`, React `^19.3.1`, Vite `^8.3.6`, Vitest `^5.1.2`.

**Anwendungssicherheit (Code-geprüft):** CSP `script-src 'self'`, Styles mit `'unsafe-inline'`; minimale Capabilities; `reqwest` nur mit `rustls`. Kein Befund, der in diesem Audit neu wäre.

## 7. Performance-Harness

`crates/core/examples/performance.rs` existiert und trennt Fixture, Scan, Vorbereitung, Transfer, Finalizing und separaten History-Write. Argumente: `--files`, `--bytes-per-file`, `--workers` (1–8).

**Fehlende Fähigkeiten für Phase D:** keine eingebauten Wiederholungen, keine Statistik (Median/Min/Max/Mittel/σ), keine Ausgabe von Dateien/s bzw. MB/s, kein Mixed-Size-Workload, keine History-Messung mit 10.000 Einträgen getrennt von der Dateianzahl, kein maschinenlesbares Ausgabeformat.

**Auffällige Transferzeit:** 14.485 ms für 1.000 × 64 B bei 4 Workern ≈ 14,5 ms pro Datei. Bei 64-Byte-Dateien ist das nicht durch Datendurchsatz erklärbar. Code-Befund: Pro Datei laufen mindestens `File::sync_all()` auf der Temp-Datei (`copier.rs:134`), ein Verzeichnis-Sync (`platform.rs:163`) sowie `sync_data()` im Recovery-Journal (`journal.rs`). Rusts Standardbibliothek verwendet auf Apple-Plattformen für `sync_all` `F_FULLFSYNC`, das den gesamten Laufwerkscache leert und parallele Worker effektiv serialisiert.
**Hypothese, nicht belegt:** Die Transferzeit wird von mehreren `F_FULLFSYNC`-Barrieren pro Datei dominiert. Sie muss durch Messung (Zeitanteil pro Sync-Aufruf, Vergleich Linux/Windows-Runner, Worker 1/2/4/8) bestätigt werden. Eine Optimierung darf die Dauerhaftigkeitsgarantie (Datei + Verzeichniseintrag + Journal vor „Erfolg“) nicht abschwächen.

## 8. Datei- und Hardware-Robustheit (Ist-Abdeckung der Core-Tests)

Durch vorhandene Tests (Testnamen geprüft) abgedeckt:
- bestehende Zieldatei wird nie ersetzt (`never_replaces_existing_target`, `refuses_to_replace_existing_destination`)
- Quelle während des Kopierens verändert (`detects_source_modified_during_copy`)
- Quelle fehlt (`missing_source_is_reported`)
- Abbruch hinterlässt weder End- noch Temp-Datei; Abbruch wird finalisiert
- Torn Journal Tail wird beim Öffnen abgeschnitten; Recovery meldet nur zuordenbare Temp-Dateien, ohne zu löschen
- Journal-Fehler beim Dateistart bricht den Kopiervorgang ab
- viele kleine Dateien, große Datei mit Byte-Progress

**Nicht durch Tests belegt (zu prüfen/ergänzen in Phase F):** voller Datenträger (`ENOSPC`), entzogene Schreibrechte während des Imports, verschwindendes Ziel- oder Quellverzeichnis mitten im Lauf (Simulation physischen Entfernens), Unicode-/NFC-NFD-Dateinamen, lange Pfade (insb. Windows `MAX_PATH`), Prozessabbruch während `Finalizing` mit anschließendem Startup-Reconcile.
Physisches Ziehen von SD-Karten/Laufwerken ist nicht automatisierbar und wird – falls gewünscht – ausschließlich als manueller Test dokumentiert.

## 9. Audio

Implementierung `src/lib/audioFeedback.ts` (Web Audio, synthetische Töne, Gain ≤ 0,06, ≤ 180 ms, standardmäßig aus, Dedup pro Session/Endstatus, Fehler isoliert). Unit-Tests in `audioFeedback.test.ts` mit gemocktem `AudioContext`. **Physische Wiedergabe auf keiner Plattform verifiziert.** Autoplay-Verhalten von WKWebView (macOS), WebView2 (Windows) und WebKitGTK (Linux) ist nicht belegt; `activateAudioFeedback()` wird bei Nutzerinteraktion aufgerufen, was die typische Autoplay-Sperre adressiert – das ist ein Code-Review-Befund, kein Plattformnachweis.

## 10. Installer, Signing, Notarisierung

| Plattform | Befund |
|---|---|
| macOS | Bundle-ID `com.projectbuilder.rawimportercs` (Altlast aus der C#-Version, für Updates/Keychain/Settings-Kontinuität relevant – vor erstem signierten Release bewusst entscheiden). `minimumSystemVersion 11.0`. `build-mac-installer.sh`: **unsigniert, nicht notarisiert**, gibt nur `codesign -dv` aus. Keine Entitlements-Datei, keine Hardened-Runtime-Konfiguration in `tauri.conf.json`. Gatekeeper blockiert den Erststart (Workaround Rechtsklick → Öffnen). |
| Windows | NSIS, `currentUser`, vier Sprachen, WebView2 per `downloadBootstrapper` (benötigt Internet bei fehlender WebView2). **Unsigniert** → SmartScreen-Warnung. Keine Signierkonfiguration. |
| Linux | ZIP, `.deb`, Arch-Paket nur x86_64 per manuellem Workflow; `.desktop`-Datei vorhanden. Kein aarch64, kein AppImage/Flatpak. Laufzeitabhängigkeit WebKitGTK 4.1. |

Kein automatisierter Release-Workflow. Versionsstand überall 3.0.1, letzter Release v3.0.1.

## 11. Dokumentation

- `README.md` (App-Repo) aktuell inkl. Audio; die Berichte liegen geordnet unter `dokumente & assets/Berichte/`.
- `ARCHITECTURE.md`, `TESTING.md`, `FEATURE_PARITY.md` existieren im App-Repo nicht. Ein `CHANGELOG.md` existiert nur im äußeren Dokumentationsordner – er wird nicht übernommen.
- `BENCHMARKING.md` beschreibt das Harness korrekt, enthält aber nur eine Einzelmessung.

## 12. Technische Hindernisse für Zyklus 7

1. **Keine macOS-native Shell.** Die verfügbare Shell ist eine Linux-VM. Für alle macOS-Nachweise braucht es entweder (a) Ausführung im macOS-Terminal durch Leon, (b) Steuerung des macOS-Terminals per Computer-Use (langsam, aber möglich), oder (c) GitHub-macOS-Runner.
2. **Keine Rust-Toolchain in der VM.** Installierbar (rustup), liefert aber Linux-aarch64-Ergebnisse. Der vorhandene `target/` enthält macOS-Artefakte; ein Linux-Build in der VM muss ein eigenes `CARGO_TARGET_DIR` außerhalb des Repos nutzen, um diese nicht zu vermischen.
3. **Git-Schreiboperationen:** In den verbundenen Ordnern ist Löschen standardmäßig gesperrt. `git fetch/commit` legen `.lock`-Dateien an und entfernen sie wieder → ohne Löschfreigabe bleiben Lock-Dateien zurück und blockieren Git. Vor dem ersten Commit ist eine Löschfreigabe für den Projektordner nötig, oder Commits/Pushes laufen im macOS-Terminal.
4. **Push-Authentifizierung:** In der VM sind keine GitHub-Zugangsdaten vorhanden (anonymer Lesezugriff funktioniert). Push muss entweder aus Leons macOS-Umgebung erfolgen oder ein Token bereitgestellt werden – Tokens gibt Claude nicht selbst ein.
5. **CI-Verifikation ohne `gh`:** öffentliche GitHub-API lesend oder Browser.
6. **macOS-E2E-Technik:** `tauri-driver` unterstützt macOS nicht. Ein macOS-Lauf erfordert einen eingebetteten WebDriver-Server in der App (z. B. ein WebDriver-Plugin, ausschließlich hinter dem Feature `e2e`), was eine neue Abhängigkeit mit eigenem Advisory-Check bedeutet. Machbarkeit und Lizenz müssen vor der Umsetzung geprüft werden; GitHub-`macos-*`-Runner sind headless-fähig, aber WebView-Rendering dort ist nicht garantiert.
7. **Nicht automatisierbar:** physische Audiowiedergabe, echtes Entfernen von Datenträgern, Gatekeeper-/SmartScreen-Erstverhalten mit echter Signatur, Signierung selbst (keine Zertifikate – und sollen auch nicht beschafft werden).

## 13. Priorisierte Risikoliste

| # | Prio | Risiko | Begründung |
|---|---|---|---|
| R1 | P1 | Kein nativer macOS-E2E-Nachweis | macOS ist Primärplattform; WKWebView-/IPC-Pfad ungetestet |
| R2 | P1 | Unsignierte, nicht notarisierte Installer (macOS/Windows) | Operativer Release-Blocker für Endnutzer; nur mit Zertifikaten lösbar |
| R3 | P1 | Unerklärte Transferzeit ≈ 14,5 ms/Datei | 10.000-Dateien-Import im Minutenbereich; Ursache unbelegt |
| R4 | P2 | Fehlerpfade `ENOSPC`, Rechteentzug, verschwindendes Laufwerk, Abbruch in `Finalizing` ungetestet | Datenintegrität unter realen Fehlern nur teilweise belegt |
| R5 | P2 | 6 RustSec-Warnungen, kein Audit in CI | `glib`-Unsoundness betrifft Linux-Build; Regressionen würden unbemerkt bleiben |
| R6 | P2 | Audio auf keiner Plattform physisch verifiziert | Funktion optional und standardmäßig aus → geringe Auswirkung |
| R7 | P2 | Lokale Zyklus-6-Ergebnisse in Zyklus 7 noch nicht reproduziert | Prüfumgebung (§3) |
| R8 | P3 | Legacy-Bundle-ID `com.projectbuilder.rawimportercs` | Vor erstem signierten Release festlegen, später teuer zu ändern |
| R9 | P3 | E2E prüft History/Journal nur auf „nicht leer“ und `Finalizing` nicht explizit | Schwache Assertions |
| R10 | P3 | Linux-Pakete nur x86_64, manuell | Paketierung nicht kontinuierlich geprüft |

## 14. Priorisierter Maßnahmenplan

| Reihenfolge | Prio | Patch | Nachweis |
|---|---|---|---|
| 0 | – | **Prüfumgebung klären** (macOS-Terminal vs. Computer-Use vs. VM+CI) und Baseline reproduzieren: fmt, clippy, test, `cargo audit`, npm test/lint/build/audit | Ergebnisse mit Umgebungsangabe in diesem Audit ergänzt |
| 1 | P2 | `ci: add cargo-audit and npm-audit jobs` – Advisory-Prüfung in CI, bekannte Warnungen sichtbar statt ignoriert | CI-Lauf zeigt Scan; keine `--ignore`-Liste ohne Begründung |
| 2 | P2 | RustSec-Analyse je Warnung (ID, Pfad via `cargo tree -i`, kompatible Updates); nur kompatible Lockfile-Updates | Tabelle in `CYCLE_7_REPORT.md`; fmt/clippy/test/audit grün |
| 3 | P1 | `perf: extend benchmark harness` – Wiederholungen, Statistik, Dateien/s, MB/s, Mixed/Large/10k-Workloads, History 1k/10k, Sync-Zeitanteil instrumentiert | `BENCHMARKING.md` mit Messreihen 1/2/4/8 Worker; Ursache der Transferzeit belegt oder widerlegt |
| 4 | P2 | `test(core): filesystem fault injection` – `ENOSPC`, Rechteentzug, verschwindendes Ziel/Quelle, Unicode/NFD, lange Namen, Abbruch in `Finalizing` + Reconcile | Neue Core-Tests auf allen drei CI-Plattformen grün; kein Erfolg bei beschädigter Datei |
| 5 | P3 | `test(e2e): stronger assertions` – `Finalizing` beobachten, History-/Journal-Inhalt prüfen | E2E Linux/Windows grün |
| 6 | P1 | `test(e2e): macOS native E2E` – nach Machbarkeitsprüfung des eingebetteten WebDrivers, strikt hinter Feature `e2e`, keine Capability-Erweiterung im Release | macOS-CI-Job grün **oder** dokumentierter technischer Ausschlussgrund |
| 7 | P1/P2 | Installer-/Signing-Audit und Release-Checkliste (Entitlements, Hardened Runtime, Notarisierungsvoraussetzungen, Windows-Signing, Bundle-ID-Entscheidung) – ohne Zertifikate, ohne Signierung | Checkliste in `CYCLE_7_REPORT.md` |
| 8 | – | Audio-Plattformmatrix: automatisiert / Code-Review / manuell auf Hardware getrennt | Manuelle Schritte für Leon; nichts als gehört behauptet, was nicht gehört wurde |
| 9 | – | Vollständiger Regressionslauf, Berichte, Release-Empfehlung | `CYCLE_7_REPORT.md`, `PATCH_REPORT.md`, `README.md` |

**Erwartete Release-Einschätzung nach heutigem Stand:** Ohne Signierung/Notarisierung und ohne macOS-E2E ist bestenfalls **CONDITIONALLY READY** realistisch; die Bedingungen werden im Abschlussbericht konkret benannt.

`main`, Tags, Releases und Remote-Refs wurden nicht verändert.

## 15. Nachtrag nach Umsetzung

Dieser Abschnitt ergänzt das Ausgangsaudit; §§1–14 bleiben unverändert und
beziehen sich auf `1cee351`.

- **Prüfumgebung (§3, §12):** Die Linux-VM konnte keine Rust-Toolchain
  installieren, weil die Netzwerkfreigabe es nicht erlaubte. Rust-Prüfungen
  (fmt, clippy, test, `cargo audit`, Lockfile) liefen deshalb auf einer
  Prüfkopie in Claudes Cloud-Umgebung, Plattformnachweise in GitHub Actions.
  Commits entstanden im lokalen Repository. Gepusht wurde per `git bundle`
  über Claudes GitHub-Verbindung, weil die VM keine Zugangsdaten hat.
  Workflow-Dateien wurden nach ausdrücklicher Freigabe per Git-Commit
  geändert.
- **R1 macOS-E2E:** umgesetzt mit einem eingebetteten WebDriver-Server, nur
  im E2E-Build (`0297ce4`); auf `macos-latest` bestanden.
- **R3 Transferzeit:** gemessen, aber nicht optimiert. Die Durability-Syncs
  pro Datei dominieren und serialisieren (siehe `BENCHMARKING.md`).
- **R4 Dateisystem-Fehler:** fünf neue Core-Tests; `ENOSPC` und physisches
  Abziehen nicht reproduziert.
- **R5 RustSec:** Audit läuft jetzt in jeder CI; durch Tauri 2.13 noch
  4 unmaintained-Warnungen, keine unsound.
- **R9 E2E-Assertions:** Journal und History werden jetzt inhaltlich geprüft.
- **R2, R6, R8, R10:** unverändert offen, siehe
  [CYCLE_7_REPORT.md](./CYCLE_7_REPORT.md) §17.
