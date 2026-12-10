# RAW Importer – Zyklus 7 Abschlussbericht

**Zielbranch:** `feature/quality-improvements`
**Ausgangs-HEAD:** `1cee351b55a5e71e7a8cc50ee72c3035b4d387a2` (Code-Stand `f8012c4`)
**Code-HEAD nach Zyklus 7:** `03b7733f299adb15734d015cd19bbf43304ccea0`
**Status:** abgeschlossen. `main` (`09e652b`), Tags und Releases sind unverändert; es gab weder Merge noch Force-Push.

## 1. Zusammenfassung

Zyklus 7 war ein Härtungs- und Release-Readiness-Zyklus ohne neue Features.
Umgesetzt wurden:

- RustSec- und npm-Advisory-Scans in jeder CI;
- ein nativer **macOS**-E2E-Test mit echtem WKWebView und echtem Rust-Backend;
- semantische Journal- und History-Prüfungen im E2E auf allen drei Plattformen;
- Dateisystem-Fehlertests für ausgeworfene Ziele, gezogene Karten, entzogene
  Rechte, Unicode-Namen und überlange Namen;
- ein reproduzierbares Benchmark-Harness mit Messreihen auf drei Plattformen;
- das Update auf **Tauri 2.13**, das die einzige Unsoundness-Warnung (`glib`)
  und eine unmaintained-Warnung beseitigt.

Native E2E ist damit erstmals auf **Linux, Windows und macOS** nachgewiesen.

**Release-Empfehlung: CONDITIONALLY READY** (siehe §19). Die harte Bedingung
sind signierte und notarisierte Installer. Dafür fehlen Zertifikate; sie
wurden absichtlich nicht beschafft.

## 2. Audit-Ergebnisse

Details stehen in [CYCLE_7_AUDIT.md](./CYCLE_7_AUDIT.md).

- Der angegebene Arbeitsordner ist selbst das Dokumentationsrepository
  (`docs/quality-cycle-3`, ohne Remote) und wurde nicht verwendet.
- Das Anwendungsrepository liegt in `RAW_Importer/` (Remote
  `Leon83858/RAW_Importer`).
- Ausgangsstand: lokal = remote = `1cee351`. Seit `f8012c4` gab es nur
  Dokumentations-Commits.

Priorisierte Risiken aus dem Audit:

| Prio | Risiko |
|---|---|
| P1 | kein macOS-E2E |
| P1 | unsignierte Installer |
| P1 | unerklärte Transferzeit |
| P2 | ungetestete Dateisystem-Fehlerpfade |
| P2 | 6 RustSec-Warnungen und kein Audit in der CI |
| P2 | Audio ohne Hardware-Nachweis |
| P3 | Legacy-Bundle-ID |
| P3 | schwache E2E-Assertions |
| P3 | Linux-Pakete nur für x86_64 |

**Prüfumgebung (Abweichung vom Zyklus 6):** Die auf dem Mac verfügbare Shell
war eine Linux-VM. Rust ließ sich dort nicht installieren, weil die
Netzwerkfreigabe es nicht erlaubte. Daher gilt:

- Code-Änderungen und Commits entstanden in Leons lokalem Repository.
- Frontend-Prüfungen liefen in einer Arbeitskopie in der VM, damit die
  macOS-`node_modules` unberührt blieben.
- `cargo fmt`, `clippy`, Tests, `cargo audit` und das Erzeugen der Lockfile
  liefen auf einer Prüfkopie mit einer Rust-Toolchain in Claudes
  Cloud-Umgebung (Rust 1.97, Linux).
- Plattformnachweise stammen aus GitHub Actions.
- Gepusht wurde per `git bundle` über Claudes GitHub-Verbindung, weil die VM
  keine Zugangsdaten hat.
- Ein lokaler Lauf auf macOS (M4) wurde in diesem Zyklus **nicht**
  durchgeführt.

## 3. macOS-E2E-Ergebnisse

`tauri-driver` unterstützt WKWebView nicht. Commit `0297ce4` bindet deshalb
für den E2E-Build `tauri-plugin-wdio-webdriver` (MIT) ein. Das Plugin startet
einen W3C-WebDriver-Server in der App; `e2e/run.mjs` startet die App direkt
mit `TAURI_WEBDRIVER_PORT` und steuert sie über dieselben W3C-Befehle wie unter
Linux und Windows.

**Abgrenzung zum Release:**

- Das Plugin ist eine optionale Abhängigkeit, nur für macOS, hinter dem
  Feature `e2e-webdriver` (impliziert `e2e`).
- Seine Berechtigung `wdio-webdriver:default` steht ausschließlich als
  Inline-Capability in `src-tauri/tauri.e2e-macos.conf.json`.
- `capabilities/default.json` ist unverändert und enthält weiterhin nur
  `core:default`, `dialog:allow-open` und `opener:allow-open-url`.
- Release-Builds aktivieren das Feature nie.

**Isolation (unverändert aus Zyklus 6, jetzt auch auf macOS):**

- Die App-Daten liegen zwingend unter dem System-Temp-Verzeichnis
  (`RAW_IMPORTER_TEST_DATA_DIR`, geprüft mit `canonicalize`).
- Settings, Legacy-Settings, SQLite und Journal werden dorthin umgeleitet.
- Quelle und Ziel sind synthetische Temp-Verzeichnisse und werden danach
  entfernt.

**Nachweis:** Der CI-Lauf
[48565417397](https://github.com/Leon83858/RAW_Importer/actions/runs/48565417397)
auf `0297ce4` meldet „Native Tauri import E2E passed“ auf `macos-latest`,
`ubuntu-22.04` und `windows-2022`.

**Verschärfte Assertions für alle Plattformen:**

- Byte-Gleichheit der Zieldateien.
- Das Journal enthält genau einen `session_started`, je zwei `file_started`
  und `file_finished` sowie einen `session_finished` mit Status `completed`.
- Die History-Datenbank (gelesen per `node:sqlite`) enthält eine Session
  `completed` mit 2/2 importierten und 0 fehlgeschlagenen Dateien und zwei
  Dateizeilen `imported`. Fehlt `node:sqlite`, gibt das Skript nur eine
  Warnung aus und prüft die History-Datenbank nicht weiter. In allen drei
  CI-Jobs war `node:sqlite` verfügbar, die Prüfung lief also.

`Finalizing` wird weiterhin nicht im E2E beobachtet: Bei zwei Dateien dauert
die Phase nur Millisekunden, ein Polling-Test wäre unzuverlässig. Die Phase ist
durch Core-Tests abgedeckt (`*_pass_through_finalizing_*`,
`finalizing_is_busy_*`).

## 4. RustSec-Bewertung

Der Scan vor Zyklus 7 (CI-Job „Security audit“,
[48560283051](https://github.com/Leon83858/RAW_Importer/actions/runs/48560283051))
fand 0 Vulnerabilities und 6 Warnungen:

| Crate | Advisory | Art | Abhängigkeitspfad | Status nach Zyklus 7 |
|---|---|---|---|---|
| `glib 0.18.5` | RUSTSEC-2024-0429 | unsound (`VariantStrIter`) | Linux: `gtk 0.18` ← `tao`/`wry`/`tauri-runtime-wry` ← `tauri 2.12` | **behoben** durch Tauri 2.13 (gtk 0.19, glib 0.22) |
| `proc-macro-error 1.0.4` | RUSTSEC-2024-0370 | unmaintained | Linux: `glib-macros 0.18.5` und `gtk3-macros 0.18` | **behoben** (mit dem GTK-0.19-Stack entfallen) |
| `chrono 0.4.45` | RUSTSEC-2026-0543 | unmaintained | **direkt** in `raw-importer-core` (EXIF-/Zeitstempel-Logik) | offen; ein Ersatz (z. B. `jiff`/`time`) wäre ein Refactoring der Datumslogik, außerhalb des Zyklus-Umfangs |
| `zbus_names 4.3.5`, `zvariant 5.15.1`, `zvariant_derive 5.15.1` | RUSTSEC-2026-0371, -0370, -0372 | unmaintained | `zbus 5.19` ← `tauri-plugin-opener` (Linux-D-Bus) | offen; keine korrigierte Version veröffentlicht, transitiv über Tauri-Plugins |

Für keine Warnung gibt es einen erzwungenen Override. Das Tauri-Update ist ein
Minor-Update innerhalb von Tauri 2 und wurde vollständig per CI geprüft (§11).
Der Scan läuft jetzt ohne Ignore-Liste in jedem CI-Lauf, also bei Pushes auf `main` und `feature/**`, bei PRs auf `main` und bei manuellem Start.

**Nach Tauri 2.13** (`cargo audit` auf der Prüfkopie und im CI-Lauf
[48568318805](https://github.com/Leon83858/RAW_Importer/actions/runs/48568318805)):
0 Vulnerabilities, 4 Warnungen (alle unmaintained, keine unsound).

## 5. Dependency-Änderungen

| Commit | Änderung |
|---|---|
| `0297ce4` | neu: `tauri-plugin-wdio-webdriver` (optional, nur macOS, nur Feature `e2e-webdriver`); Cargo.lock bekam nur neue Pakete |
| `03b7733` | `tauri` ~2.12.4 → ~2.13.0, `tauri-build` ~2.7.3 → ~2.8.0, `tauri-plugin-dialog` ~2.8.4 → ~2.9.0, `tauri-plugin-opener` ~2.7.2 → ~2.7.3; npm `@tauri-apps/api` und `@tauri-apps/cli` 2.13.0, `@tauri-apps/plugin-dialog` 2.9.0, `@tauri-apps/plugin-opener` 2.7.3; WebDriver-Plugin `=2.0.0-next.1` |

Zum WebDriver-Plugin in `03b7733`: Version 1.5.1 verlangt gtk 0.18 und kann
nicht neben Tauri 2.13 existieren. 2.0.0-next.1 ist eine Vorabversion, aber
nur im E2E-Build aktiv.

`npm audit` und `npm audit --omit=dev` melden vor und nach dem Update jeweils
0 Befunde.

## 6. Performance-Messungen

Siehe [BENCHMARKING.md](./BENCHMARKING.md). Das Harness misst jetzt:

- die Lasten small, many-small, mixed und large mit 1/2/4/8 Workern;
- 5 bzw. 3 Wiederholungen mit Median, Min, Max, Mittelwert und
  Standardabweichung;
- Dateien/s und MB/s;
- History-Writes mit 1.000 und 10.000 Zeilen;
- eine isolierte Durability-Probe.

Messreihen auf Linux, macOS und Windows stammen aus Lauf
[48563151024](https://github.com/Leon83858/RAW_Importer/actions/runs/48563151024).

**Kernaussage:**

- Bei kleinen Dateien dominieren die Durability-Syncs: Sie machen auf den
  Runnern 39 %, 47 % bzw. 68 % der Transferzeit aus.
- Die Syncs serialisieren: Von 1 auf 2 Worker verbessern sich macOS und
  Windows um ≈ 20 %. Darüber gibt es keinen Gewinn mehr, und Windows wird ab
  4 Workern langsamer.
- Die 14,5 ms pro Datei auf dem M4 sind mit teuren `F_FULLFSYNC`-Aufrufen
  plausibel, aber ohne lokalen Probe-Lauf nicht belegt.

Es wurde keine Optimierung vorgenommen, und kein Integritätsmechanismus wurde
verändert.

## 7. Audio-Plattformtests

| Prüfpunkt | Automatisiert getestet | Durch Code-Review geprüft | Manuell auf Hardware verifiziert |
|---|---|---|---|
| Erfolg / mit Fehlern / Abbruch / fataler Fehler | ja (Vitest, 4 Töne) | ja | **nein** |
| Deaktiviert (Standard) | ja | ja | nein |
| Lautstärke- und Dauergrenze (Gain 0,06, 180 ms) | ja | ja | nein |
| Deduplizierung pro Session/Endstatus | ja | ja | nein |
| WebView-Neustart während eines Imports | nein (nur Zyklus-6-Review) | ja: aktive Session-ID kommt aus `SessionSnapshot`; abgeschlossene Sessions lösen nichts aus | nein |
| Audiofehler beeinflusst Import nicht | ja | ja (`try/catch`, nur `console.warn`) | nein |
| Autoplay-Sperre | nein | ja: `activateAudioFeedback()` läuft bei Klick auf „Import starten“ und beim Einschalten der Option, also mit Nutzergeste. **Lücke:** Nach einem WebView-Neustart während eines Imports gibt es keine neue Geste; `resume()` kann dann scheitern, und der Ton bleibt möglicherweise stumm. Der Import ist davon nicht betroffen. | nein |
| AudioContext-Lifecycle und Speicher | teilweise | ja: ein lazily erzeugter Kontext pro Prozess; Oszillator und Gain werden nach `ended` getrennt; der Kontext wird bis zum App-Ende nicht geschlossen (vom OS freigegeben) | nein |
| Latenz | nein | Start auf `currentTime` ohne Puffer | **nicht gemessen** |

**Keine physische Wiedergabe wurde gehört oder verifiziert**, auf keiner
Plattform. Manueller Test für macOS, Windows und Linux: Option
„Soundfeedback“ einschalten, einen Import mit einer synthetischen Datei
starten, Erfolgston hören. Danach Abbruch, eine Datei ohne Leserecht (Fehler)
und ein ungültiges Ziel (fataler Fehler) prüfen.

## 8. Hardware- und Dateisystemtests

Neue Core-Tests (`d83a727`, `92a1d56`) in `crates/core/src/copier.rs`:

| Szenario | Test | Plattform | Ergebnis |
|---|---|---|---|
| Zielordner verschwindet während des Kopierens (Ziellaufwerk ausgeworfen) | `destination_directory_removed_during_copy_fails_without_a_final_file` | Unix | Fehler, keine Zieldatei, Quelle unverändert |
| Quellordner verschwindet während des Kopierens (Karte gezogen) | `source_removed_during_copy_is_reported_as_vanished` | Unix | `SourceVanished`, keine Zieldatei, keine Temp-Reste |
| Schreibrecht vor der Finalisierung entzogen | `write_permission_revoked_before_finalising_keeps_only_an_attributable_temp_file` | Unix, nicht root | `PermissionDenied`, keine Zieldatei; genau eine Temp-Datei mit Marker und Session-Tag bleibt für die Recovery zuordenbar |
| Unicode-Namen (NFC/NFD, CJK, Emoji) | `unicode_file_names_are_copied_byte_exact` | alle | byte-genau |
| Überlanger Name (240 Byte) | `overlong_temp_name_fails_cleanly_without_partial_output` | alle | sauberer Fehler, keine Ausgabe |

Schon vorhanden und weiter grün: nie überschreiben, Quelle während des
Kopierens geändert, fehlende Quelle, Abbruch ohne Reste, abgeschnittenes
Journal-Ende, Startup-Reconcile, viele kleine und große Dateien.

**Nicht reproduziert:**

- Voller Datenträger (`ENOSPC`): bräuchte ein kleines Loop-Dateisystem mit
  Root-Rechten.
- Physisches Abziehen echter Datenträger: per Pfadentfernung simuliert,
  nicht mit Hardware.
- Prozessabbruch während `Finalizing`: nur über die bestehenden
  Reconcile-Tests, nicht per Kill-Test.

**Neue Befunde (P3, dokumentiert, nicht geändert):**

1. **Lange Namen:** Der Temp-Name hängt Marker, Session-Tag und Nonce an.
   Bei 255 Byte als Grenze (NAME_MAX) lassen sich Dateinamen ab 217 Byte deshalb nicht importieren; der Temp-Name braucht 39 Byte Zusatz, obwohl
   sie gültig wären. Der Import bricht sauber ab. Ein Fix muss Temp-Benennung
   und Recovery-Erkennung (`find_temp_files`) gemeinsam ändern.
2. **Fehlercode:** Verschwindet das Ziel, wird `SourceVanished` gemeldet,
   weil die Metadaten der Temp-Datei fehlen. Die Meldung zeigt damit auf die
   Quelle statt auf das Ziel.
3. **Rechte entzogen:** Fällt das Schreibrecht vor dem Rename weg, kann die
   Temp-Datei nicht gelöscht werden. Sie bleibt durch die Recovery
   zuordenbar.

## 9. Installer-Audit

| Plattform | Befund |
|---|---|
| macOS | `.app` und `.dmg` über `scripts/build-mac-installer.sh`, nicht in der CI. Bundle-ID `com.projectbuilder.rawimportercs` (Altlast). Minimum macOS 11. Keine Entitlements-Datei, keine Hardened-Runtime-Einstellung, keine `signingIdentity`. Unsigniert, nicht notarisiert; Gatekeeper blockiert den ersten Start (Rechtsklick → Öffnen). |
| Windows | NSIS, Installation `currentUser`, 4 Sprachen. WebView2 per `downloadBootstrapper`: Fehlt WebView2, lädt der Installer es während der Installation herunter, die dafür Internet braucht. Unsigniert, SmartScreen-Warnung zu erwarten. Kein CI-Paketierungsjob. |
| Linux | ZIP, `.deb` und Arch-Paket nur für x86_64, über den manuell gestarteten Workflow. Das ZIP-Skript unterstützt lokal auch `--arch aarch64`. Laufzeitabhängigkeiten `libwebkit2gtk-4.1-0`, `libgtk-3-0`, `libayatana-appindicator3-1`, `libxdo3`. Desktop-Datei mit DE-Lokalisierung. Mit Tauri 2.13 bleibt die WebKitGTK-4.1-Linie (webkit2gtk-rs 3.1, libsoup3) bestehen; die Paket-Abhängigkeiten müssen nicht geändert werden, wurden aber in diesem Zyklus nicht neu paketiert und installiert. |

## 10. Release-Signing-Status und Checkliste

Es wurde nichts signiert, keine Zugangsdaten wurden beschafft und nichts
wurde veröffentlicht.

**Release-Checkliste (vor einem öffentlichen Release, je Schritt freigeben):**

1. Bundle-ID entscheiden: `com.projectbuilder.rawimportercs` behalten
   (Kontinuität für Settings und Keychain) oder vor dem ersten signierten
   Release migrieren.
2. macOS:
   - Apple-Developer-ID-Zertifikat;
   - `bundle.macOS.signingIdentity` setzen;
   - Hardened Runtime ist bei Tauri Standard; Entitlements nur bei Bedarf,
     aktuell keine nötig (kein Netzwerk-Server, keine Kamera);
   - Notarisierung mit `notarytool` (App-spezifisches Passwort oder
     API-Key);
   - `stapler`, danach Gatekeeper-Test auf frischem macOS (`spctl -a -vv`).
3. Windows:
   - Code-Signing-Zertifikat (OV/EV oder Azure Trusted Signing);
   - `bundle.windows.signCommand` bzw. `certificateThumbprint` setzen;
   - SmartScreen-Reputation einplanen;
   - Installation und Deinstallation auf frischem Windows 10 und 11, mit und
     ohne vorinstalliertes WebView2.
4. Linux: Pakete neu bauen, unter Ubuntu 22.04/24.04 und Arch installieren und
   wieder deinstallieren, Startmenüeintrag und Icon prüfen. Optional aarch64.
5. Versionen anheben (Cargo, npm, `tauri.conf.json` synchron), `CHANGELOG`
   ergänzen, SHA-256-Dateien erzeugen.
6. Vollständige CI auf dem Release-Commit grün, inklusive E2E auf allen drei
   Plattformen und Security-Audit.
7. Manuelle Audio-Prüfung (§7) und ein echter Kamera-Karten-Import pro
   Plattform.
8. Benchmark-Probe lokal auf Apple-Hardware (siehe BENCHMARKING.md).
9. Merge nach `main`, Tag und Release, ausschließlich nach ausdrücklicher
   Freigabe durch Leon.

## 11. Regressionstests

| Prüfung | Ergebnis |
|---|---|
| `cargo fmt --all -- --check` | bestanden (CI Ubuntu; lokal auf Prüfkopie) |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | bestanden (CI Ubuntu); Core-Clippy auf macOS und Windows bestanden |
| `cargo test --workspace --all-features` | Ubuntu: 152 Core-Tests + 1 Tauri-Shell-Test; macOS-Core: 151; Windows-Core: 142 (Unix-only-Tests entfallen) – alle bestanden |
| `cargo audit` | 0 Vulnerabilities; 6 → 4 Warnungen (§4) |
| `npm test` | 8/8 bestanden |
| `npm run lint` | bestanden |
| `npm run build` | bestanden (ts-rs-Typen, `tsc`, Vite) |
| `npm audit`, `npm audit --omit=dev` | jeweils 0 |
| Native E2E Linux / Windows / macOS | bestanden (§3, §13) |

Kein Test wurde entfernt oder abgeschwächt. Die bekannte ts-rs-Warnung zu
`serde(transparent)` besteht weiter und betrifft nur das Tooling.

## 12. Lokale Testergebnisse

- **Linux-VM auf Leons Mac** (Node 22.23.5, npm 10.9.9): `npm test` 8/8,
  ESLint, `npm audit` 0/0 – vor und nach dem Tauri-Update.
- **Prüfkopie in Claudes Cloud-Umgebung** (Linux, Rust 1.97):
  - rustfmt und Clippy für Harness und Copier-Tests;
  - `cargo test -p raw-importer-core copier`: 12 bestanden; der Rechte-Test
    zählt dabei mit, kehrt als root aber sofort zurück, sodass effektiv 11
    liefen;
  - `npm run build` nach Tauri 2.13;
  - `cargo audit` nach Tauri 2.13;
  - Lockfile-Erzeugung.
- **Kein Lauf auf macOS/M4 in diesem Zyklus.** macOS-Nachweise stammen
  ausschließlich aus GitHub Actions.

## 13. GitHub-CI-Ergebnisse

| Commit | Lauf | Ergebnis |
|---|---|---|
| `14e37cb` CI-Advisory-Scans | [48560283051](https://github.com/Leon83858/RAW_Importer/actions/runs/48560283051) | 7/7 erfolgreich |
| `1ff5197` Benchmark + Fehlertests | [48563150822](https://github.com/Leon83858/RAW_Importer/actions/runs/48563150822) | 7/7 erfolgreich |
| `1ff5197` Benchmark-Workflow | [48563151024](https://github.com/Leon83858/RAW_Importer/actions/runs/48563151024) | 3/3 erfolgreich |
| `0297ce4` macOS-E2E | [48565417397](https://github.com/Leon83858/RAW_Importer/actions/runs/48565417397) | 8/8 erfolgreich, inklusive macOS-E2E |
| `03b7733` Tauri 2.13 | [48568318805](https://github.com/Leon83858/RAW_Importer/actions/runs/48568318805) | 8/8 erfolgreich, inklusive E2E auf allen drei Plattformen; `cargo audit` 4 Warnungen. Der erste Versuch des macOS-E2E-Jobs bekam keinen Runner zugewiesen (Kapazität, kein Codefehler) und lief nach einem Neustart nur dieses Jobs erfolgreich durch. |

Die Commits `921da0c`, `d83a727`, `92a1d56` und `1ff5197` wurden gemeinsam
gepusht. CI-Nachweise liegen daher für den Spitzen-Commit `1ff5197` vor,
nicht einzeln je Commit.

## 14. Code-Review

- **Benchmark-Patch:** unabhängiger Review-Agent. Gefunden wurden zwei
  P0-Befunde (Clippy `type_complexity`, eine rustfmt-Abweichung), beide vor
  dem Push behoben (`1ff5197`). P2/P3 umgesetzt: Aufräumfehler werden
  gemeldet, ein Schritt pro Last mit Timeout, `--locked`, Grenzen in der
  Ausgabe, explizite n/a-Zeile für Windows.
- **Fehlertests, macOS-E2E, Tauri-Update:** Selbst-Review des Diffs plus
  rustfmt/Clippy/Tests/`cargo audit` auf der Prüfkopie. Abschluss-Review der
  Berichte siehe §17.
- **Sicherheit:** Die Release-Capability ist unverändert. Das WebDriver-Plugin
  ist hinter Feature und Plattform abgegrenzt, die Release-Konfiguration
  bindet es nicht ein. Die E2E-Daten bleiben auf Temp beschränkt.
- **Datenintegrität:** Kein Produktionscode im Kopier-, Journal-, History-
  oder Recovery-Pfad wurde geändert; Zyklus 7 fügt nur Tests,
  Messwerkzeuge, CI und Dependencies hinzu.
- **Race Conditions:** Das Harness wartet auf terminale Snapshots. Der
  Import-Thread kann History und Journal danach noch kurz offen halten; das
  Aufräumen ist deshalb tolerant und meldet Fehler.

## 15. Commit-SHAs

| SHA | Inhalt |
|---|---|
| `14e37cb7a48161291f3f9caa734cf448ebae5702` | ci: RustSec- und npm-Advisory-Scans |
| `921da0c` | perf: Multi-Workload-Benchmark und Workflow |
| `d83a727` | test(core): Dateisystem-Fehlertests |
| `92a1d56` | style(core): rustfmt für die Fehlertests |
| `1ff5197cdfedf4ecccedf6d490cb4f74792d6652` | perf: Review-Befunde des Benchmarks |
| `0297ce482689e9b68eb9bab1f5a3416bce989e46` | test(e2e): macOS-E2E, schärfere Assertions |
| `03b7733f299adb15734d015cd19bbf43304ccea0` | build(deps): Tauri 2.13 |

Der Dokumentations-Commit dieses Berichts folgt auf `03b7733`; seine SHA steht
im [PATCH_REPORT](../00%20Gesamtverlauf/PATCH_REPORT.md).

## 16. Remote-Verifikation

Nach jedem Push wurde `git ls-remote origin refs/heads/feature/quality-improvements`
gegen den lokalen HEAD geprüft: `14e37cb`, `1ff5197`, `0297ce4` und `03b7733`
stimmten jeweils überein. `main` steht unverändert auf `09e652b`.

## 17. Offene Probleme

| Prio | Problem |
|---|---|
| P1 | Installer unsigniert und nicht notarisiert (macOS, Windows) |
| P2 | Durability-Syncs serialisieren bei kleinen Dateien; lokaler Probe-Nachweis auf Apple-Hardware fehlt; Optimierung (z. B. Journal-Gruppen-Commit) nur mit Recovery-Tests |
| P2 | Audio nicht auf Hardware gehört (§7) |
| P2 | `ENOSPC` und echtes Datenträger-Abziehen nicht reproduziert |
| P2 | 4 RustSec-Warnungen (unmaintained: `chrono` direkt; zbus-Familie transitiv) |
| P3 | Dateinamen ab 217 Byte nicht importierbar (§8.1) |
| P3 | Fehlercode `SourceVanished` bei ausgeworfenem Ziel (§8.2) |
| P3 | macOS-E2E nutzt eine Vorabversion des WebDriver-Plugins (nur Testbuild) |
| P3 | Legacy-Bundle-ID; Linux nur x86_64; kein CI-Paketierungsjob für macOS/Windows |
| P3 | macOS-arm64-Runner sind knapp; Jobs können ohne Codefehler abbrechen (gesehen bei `03b7733`, Neustart nötig) |

## 18. Restrisiken

- **Echte Kamera-RAW-Dateien, echte Speicherkarten und USB-Trennungen** wurden
  nur synthetisch oder simuliert geprüft.
- **Performance auf realer Hardware** kann deutlich von den Runner-Zahlen
  abweichen, vor allem bei `F_FULLFSYNC` auf Apple-SSDs.
- **WebView-Unterschiede** jenseits des getesteten Importpfads sind nicht
  durch E2E abgedeckt: Dialoge, Menüs, Theme.
- **Tauri 2.13 und der neue GTK-Stack** sind durch Build, Workspace-Tests und
  Linux-E2E geprüft, aber nicht durch eine manuelle Installation der
  Linux-Pakete.

## 19. Release-Empfehlung

| Bereich | Bewertung | Nachweis |
|---|---|---|
| Funktionalität | gut | E2E auf drei Plattformen, 152 Core-Tests |
| Datenintegrität | gut | No-Replace, Journal, Recovery; neue Fehlertests; kein Integritätscode geändert |
| Zuverlässigkeit | gut mit Lücken | `ENOSPC`, Hardware-Trennung und Kill während Finalizing nicht real getestet |
| Performance | ausreichend, kleine Dateien langsam | Benchmark §6; Ursache eingegrenzt, nicht optimiert |
| UX | unverändert gegenüber Zyklus 5/6 | – |
| Accessibility | unverändert gegenüber Zyklus 5 | keine neue Prüfung |
| Internationalisierung | unverändert | Unicode-Dateinamen jetzt getestet |
| Audio | nicht hardware-verifiziert | §7 |
| E2E-Testabdeckung | deutlich verbessert | Linux, Windows, macOS |
| Cross-Platform | gut | CI auf drei Betriebssystemen |
| Security | gut | 0 Vulnerabilities, 4 unmaintained-Warnungen, minimale Capabilities |
| Packaging | unzureichend für Endnutzer | unsigniert, nicht notarisiert |
| Release Readiness | bedingt | siehe unten |

**Ergebnis: CONDITIONALLY READY.** Ein Release kann vorbereitet werden, sobald:

1. macOS-Installer signiert, notarisiert und auf einem frischen System durch
   Gatekeeper geprüft sind und der Windows-Installer signiert ist;
2. auf jeder Zielplattform mindestens einmal ein echter Kamera-Karten-Import
   und die Audiowiedergabe manuell bestätigt sind;
3. die CI auf dem Release-Commit vollständig grün ist, inklusive E2E auf allen
   drei Plattformen.

Merge, Tag und Release bleiben Leons Entscheidung.
