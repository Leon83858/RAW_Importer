# RAW Importer – Zyklus 6 Audit

**Stand:** 2026-12-10  
**Branch:** `feature/quality-improvements`  
**Geprüfter HEAD:** `01c4e6996b24c410699694a73fe76714117e33e7`  
**Ergebnis:** Audit abgeschlossen; vor diesem Bericht wurden keine Produktdateien oder Dependencies geändert.

## 1. Repository- und Branchstatus

- Lokaler Branch und `origin/feature/quality-improvements` stimmen überein;
  Divergenz `0 0`, Worktree sauber.
- Der Feature-Branch liegt 19 Commits vor `main` (`09e652b7655d070cf1c4a187b724782a35f5796b`).
- Der letzte veröffentlichte Release ist **v3.0.1** vom 2026-11-18.
- Die letzten fünf dokumentierten Zyklen wurden geprüft. Zyklus 4 deckt
  Recovery, Journal-Wiederholung und No-Replace-Finalisierung ab; Zyklus 5
  Dialog-Fokus, Reduced Motion, Scan-Ansagen und Settings-Persistenz.
- `main`, Releases und Remote-Branches wurden nicht verändert.

## 2. Aktueller Funktions- und Architekturstand

- Das Rust-Core-Modell enthält `Finalizing`, `Completed`,
  `CompletedWithErrors`, `Cancelled` und `Failed`. History und Journal werden
  vor dem terminalen Erfolgszustand persistiert. Der lokale Testlauf umfasst
  Regressionen für große Dateien, viele kleine Dateien, parallele Imports,
  Abbruch und History-/Journal-Fehler.
- `SessionSnapshot` enthält eine Session-ID im `result`; frühe Fehler können
  stattdessen nur `error` enthalten. Das Frontend verwirft veraltete
  Snapshots über `seq`, koppelt terminale Snapshots derzeit aber nicht an
  Audio.
- Der Prozess stellt beim Start einen neuen `ImportSession` bereit und
  reconciled Recovery-Daten vor dem UI-Start. Es gibt keine History-UI, die
  einen alten erfolgreichen Import nachträglich als Live-Abschluss meldet.
  Audio muss zusätzlich auf eine in diesem Prozess gestartete Session
  begrenzt und pro Session/Ereignis dedupliziert werden.
- `ScanProgress.tsx` ist im Code vorhanden und an den Scan-Status gebunden;
  der fehlende Knoten im Architekturmodell ist eine Dokumentationslücke,
  kein fehlendes Laufzeitmodul.
- Es gibt keine Audio-Implementierung, keine Soundeinstellung und keine
  Audioressource oder zugehörige Lizenzangabe. Die vorhandene
  Settings-Persistenz serialisiert vollständige Snapshots und eignet sich als
  Integrationspunkt.

## 3. Lokale Baseline und CI

**Lokale Umgebung:** macOS 27.3, Apple Silicon (`arm64`), Rust/Cargo 1.99.1,
Node.js 26.14.0, npm 11.21.3.

| Prüfung | Ergebnis |
|---|---|
| `cargo fmt --all -- --check` | bestanden |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | bestanden |
| `cargo test --workspace --all-features` | 146 bestanden, 0 fehlgeschlagen |
| `npm run lint` | bestanden |
| `npm run build` | bestanden (Binding-Generierung, TypeScript und Vite) |

`ts-rs` meldet beim Binding-/Testlauf wiederholt, dass es
`serde(transparent)` nicht parsen kann; der Lauf ist erfolgreich und Clippy
mit `-D warnings` besteht. Dieser Hinweis ist kein durch Zyklus 6 erzeugter
Fehler und bleibt als Tooling-Warnung sichtbar.

Der letzte GitHub-CI-Lauf auf dem geprüften HEAD ist
[48523373851](https://github.com/Leon83858/RAW_Importer/actions/runs/48523373851).
Alle vier Jobs bestanden: Frontend, Ubuntu-Workspace/Tauri, macOS-Core und
Windows-Core. Das ist kein nativer Desktop-E2E-Lauf: Tauri wird auf Ubuntu
kompiliert und getestet; macOS/Windows prüfen den Core.

Es existiert kein Frontend-Testskript und kein Frontend-, Component-, IPC-,
WebDriver- oder Tauri-E2E-Testbestand. Der aktuelle lokale Prüfzyklus ist
deshalb keine Abdeckung der realen WebView-/IPC-Integration.

## 4. E2E-Auswahl und Testgrenzen

Die offizielle Tauri-v2-Dokumentation empfiehlt WebdriverIO mit
`@wdio/tauri-service`. Der Embedded-WebDriver-Provider ist laut
[Tauri-WebDriver-Dokumentation](https://v2.tauri.app/develop/tests/webdriver/)
für Windows, Linux und macOS verfügbar; direktes `tauri-driver` deckt Desktop
nicht auf macOS ab. Der geprüfte Service ist Version 1.5.1 (MIT), benötigt
WebdriverIO 9 und Node >=18.20; dies passt zu Node 22 in CI und der lokalen
Node-26-Umgebung.

`@tauri-apps/api/mocks` ist bereits als Teil der installierten Tauri-API
verfügbar. Laut
[Tauri-Mocking-Dokumentation](https://v2.tauri.app/develop/tests/mocking/)
fälscht `mockIPC` jedoch den IPC-Aufruf und führt kein Rust-Backend aus. Es
eignet sich für schnelle Frontend-/IPC-Vertragstests, nicht als Ersatz für
echte Importintegration.

**Empfohlene, nicht redundante Aufteilung:**

1. Vitest + React Testing Library für isolierte UI-/Settings-/Audio- und
   IPC-Vertragstests mit kontrollierten Doubles.
2. WebdriverIO/Tauri Embedded für einen kleinen nativen Smoke-/Importlauf
   mit temporären synthetischen Quell- und Zielverzeichnissen und echtem
   Rust-Backend.
3. Bestehende Rust-Core-Tests bleiben die deterministische Abdeckung von
   Dateisystem-, Journal-, History- und Recovery-Randfällen.

Der optionale WDIO-Tauri-Plugin-Teil kann JavaScript im WebView ausführen
und benötigt zusätzliche Tauri-Capabilities. Laut
[Plugin-Setup](https://webdriver.io/docs/desktop-testing/tauri/plugin-setup)
ist er ausschließlich für Tests gedacht. Falls er zum sicheren Steuern
synthetischer Pfade nötig ist, muss er über ein separates E2E-Build-/Config-
Profil mit separaten Berechtigungen eingebunden werden; er darf nicht in
Release-Builds oder die Standard-Capability gelangen.

## 5. Performance-Baseline und Lücken

Der Bericht [CYCLE_5_AUDIT.md](./CYCLE_5_AUDIT.md) enthält historische
synthetische Werte, darunter 6,453 s für 1.000 kleine Dateien und 65,390 s
für 10.000 kleine Dateien bei vier Workern sowie 77 ms für drei synthetische
32-MiB-Dateien. Diese Werte wurden in diesem Audit nicht wiederholt. Ein
eingechecktes Benchmark-Harness, eine dokumentierte Hardware-/Cache-
Methodik und ein wiederholbarer Datenbestand sind im Repository nicht
vorhanden; die Zahlen sind deshalb keine aktuelle, reproduzierbare
Performance-Baseline.

UI-Reaktionszeit, Event-Frequenz unter Last, realer Datenträgerdurchsatz,
Audio-Latenz und systematische Worker-Vergleiche sind nicht gemessen. Keine
Performanceoptimierung ist vor Erstellung eines reproduzierbaren Harnesses
begründet. Transfer- und Finalizing-Zeit müssen im Harness separat erfasst
werden; Integritäts-Syncs dürfen nicht zugunsten eines Benchmarks entfallen.

## 6. Cross-Platform-Befund

- **Lokal ausgeführt:** macOS arm64; vollständiger lokaler Rust- und
  Frontend-Prüfzyklus bestanden.
- **GitHub Actions:** Core-Tests auf macOS und Windows; Workspace-/Tauri-
  Kompilierung und Tests auf Ubuntu.
- **Nicht nachgewiesen:** Native App-E2E auf Windows/Linux, Audiowiedergabe
  auf physischen Geräten, externe Datenträger-Trennung und manuelle
  Installation auf allen drei Desktop-Plattformen.
- Der einzige Paketierungs-Workflow ist manuell auslösbar und baut Linux-
  Installer für x86_64. macOS-/Windows-Pakete werden über lokale Skripte
  erzeugt, nicht im normalen CI-Lauf.

Ein erfolgreicher CI-Lauf wird daher nicht als vollständiger
Plattform-Integrationstest gewertet. GitDiagram wurde nicht neu geprüft:
der Feature-Branch ist nicht der dargestellte Default-Branch und dieser
Audit hat keine Architekturänderung vorgenommen.

## 7. Security- und Dependency-Audit

`npm audit` meldet **8 Dev-Dependency-Schwachstellen**: eine kritische
`cross-spawn`-Advisory und sieben moderate Befunde im
TypeScript-ESLint-/`minimatch`-Abhängigkeitsbaum. `cross-spawn` liegt im
gesperrten Bereich `<7.1.0`; die Advisory beschreibt Windows-
Command-Injection. Alle Befunde melden verfügbare Fixes. Der Abhängigkeitsbaum
ist derzeit nur für Entwicklungs-/CI-Werkzeuge relevant, die Advisory wird
aber wegen der Kritikalität zuerst gezielt behoben. `npm audit --omit=dev`
meldet **0 Produktions-Schwachstellen**.

`npm outdated` zeigt mehrere Updates innerhalb bestehender Ranges, darunter
`typescript-eslint` 8.72.1 → 8.75.0, Vite 8.3.6 → 8.4.2 sowie Tauri-Patches.
Neuere Major-Versionen von ESLint und TypeScript sind ebenfalls verfügbar;
sie werden nicht pauschal aktualisiert. Bis zum Abschluss des Audits wurde
kein Dependency-Update angewendet.

`cargo audit` und `cargo deny` sind nicht installiert. GitHub-Dependabot-
Alerts waren laut vorheriger Repository-Abfrage deaktiviert (API lieferte
403). Für Rust-Abhängigkeiten wird deshalb **kein cleanes Advisory-Ergebnis**
behauptet.

Die Standard-Capability enthält nur `core:default`, Dialog-Open und
Opener-Open-URL; es gibt keine WebView-Freigabe für Dateisystem oder Shell.
Die CSP erlaubt Skripte nur von `'self'`; Styles erlauben `'unsafe-inline'`.
Keine Treffer für `dangerouslySetInnerHTML` oder `eval` wurden im
Projektcode gefunden. `unsafe` ist in den erwarteten OS-spezifischen
Dateioperationen in `platform.rs` und einem Unix-UID-Check konzentriert.
Der WDIO-Testplugin-Hinweis oben ist wichtig, weil dessen Execute-Funktion
die Produktions-Sicherheitsgrenze erweitern würde, falls sie nicht isoliert
wird.

## 8. Release Readiness

- Versionsnummern in Cargo-, npm- und Tauri-Konfiguration sind 3.0.1 und
  konsistent. Letzter veröffentlichter Release: v3.0.1.
- Ein automatisierter Release-/Signing-Workflow existiert nicht. Nur der
  Linux-Installer-Workflow ist manuell auslösbar.
- Die Build-Skripte kennzeichnen macOS und Windows Installer ausdrücklich
  als unsigniert; macOS ist nicht notarisiert. SHA-256-Dateien ersetzen
  keine Signatur. Windows-Installationen können den WebView2-Bootstrapper
  benötigen.
- Der aktuelle Stand ist noch nicht release-ready: fehlende native
  E2E-/Audio-Nachweise, fehlendes reproduzierbares Performance-Harness,
  offene kritische Dev-Dependency-Advisory, kein vollständiger Rust-
  Advisory-Scan und unsignierte Installer.
- Es wird weder ein Release erstellt noch eine Signierung versucht.

Die vorhandenen externen `ARCHITECTURE.md`, `TESTING.md`,
`FEATURE_PARITY.md` und `CHANGELOG.md` enthalten überholte Prüfstände bzw.
den älteren Modellstand. Sie werden nach den Implementierungspatches mit
dem tatsächlichen Code abgeglichen; veröffentlichte Changelog-Abschnitte
bleiben unverändert.

## 9. Priorisierter Maßnahmenplan

| Prio | Maßnahme | Abschlussnachweis |
|---|---|---|
| P1 | Nur die betroffenen Dev-Abhängigkeiten innerhalb kompatibler Ranges aktualisieren. | `npm audit` ohne offene betroffene Advisory; Lint/Build und Windows-CI bestanden. |
| P1 | Frontend-Testschicht und echte Tauri-E2E-Schicht getrennt einrichten; Testplugin nur im isolierten E2E-Profil. | Komponenten-/IPC-Tests plus nativer Workflow mit temporären Fixtures und echtem Backend. |
| P1 | Optionales Audio mit lokaler, eindeutig lizenzierter Ressource und persistenter Einstellung implementieren. | Tests für Erfolg, Fehler, Abbruch, Deduplizierung, Disabled-Default, Lautstärkegrenzen und Fehlerisolation; reale Plattformwiedergabe getrennt dokumentiert. |
| P1 | Reproduzierbares synthetisches Benchmark-Harness erstellen und zunächst nur messen. | Dokumentierte OS-/Hardware-/Cache-Umgebung und separate Scan-, Transfer-, Finalizing- und History-Messwerte; keine Optimierung ohne Baseline. |
| P1 | Native E2E-Smoke-Checks auf macOS, Windows und Linux in CI ergänzen, ohne Core-Matrix zu duplizieren. | Plattformjobs führen tatsächlichen App-/IPC-/Dateisystempfad aus; nicht automatisierbare Hardwaregrenzen bleiben explizit. |
| P2 | Externe Architektur-, Test-, Feature-Paritäts- und Changelog-Dokumente aktualisieren. | Alte Aussagen korrigiert, `ScanProgress` tatsächlichem Code zugeordnet, `Unreleased` ergänzt. |
| P2 | Abschlussprüfung der Release-Artefakte und Risikoliste. | Build-/Signierungsstatus je Plattform belegt; keine Veröffentlichung oder Secret-Beschaffung ohne Freigabe. |

**Nächster Patch:** gezielte Behebung der kritischen `cross-spawn`-Dev-
Dependency-Advisory. Das ist der wichtigste klar begrenzte Low-Risk-Schritt;
es erfolgt kein pauschales Upgrade oder Major-Update.
