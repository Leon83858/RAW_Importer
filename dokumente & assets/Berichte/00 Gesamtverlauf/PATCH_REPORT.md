# PATCH_REPORT.md

## Zyklus 1
### Zusammenfassung
Phase-1-Untersuchung abgeschlossen (siehe [`AUDIT.md`](../Zyklus%2001/AUDIT.md)). Erster, risikoarmer
Patch durchgeführt: `cargo fmt`-Drift in `crates/core/src/formats.rs`
behoben. Reine Formatierung, keine Verhaltensänderung.

### Änderungen
- `crates/core/src/formats.rs`: zwei `.map().collect()`-Ketten gemäß
  rustfmt-Standardstil umbrochen (in `descriptors()` und im zugehörigen
  Test `descriptors_mirror_registry`).
- [`AUDIT.md`](../Zyklus%2001/AUDIT.md) neu erstellt (Phase-1-Bericht, Top-5-Priorisierung).

### Behobene Probleme
- `cargo fmt --all -- --check` schlug vor dem Patch mit zwei Diffs fehl;
  nach dem Patch meldet der Check keine Abweichung mehr.

### Tests
Alle Prüfungen wurden tatsächlich ausgeführt (nicht nur behauptet):

| Prüfung | Befehl | Ergebnis |
|---|---|---|
| Formatierung | `cargo fmt --all -- --check` | ✅ sauber (vorher: 2 Diffs) |
| Lints | `cargo clippy --workspace --all-targets --all-features -- -D warnings` | ✅ keine Warnungen |
| Unit-Tests | `cargo test --workspace` | ✅ 82 bestanden, 0 fehlgeschlagen |
| Lint (Frontend) | `npm run lint` | ✅ sauber |
| Build | `npm run build` | ✅ erfolgreich (Typgenerierung + `tsc --noEmit` + `vite build`) |

### GitHub
- Branch: `feature/quality-improvements` (neu erstellt von `main` @ `09e652b`)
- Commit-SHA: `695228d7c5e2afc7142a204ec183ef05d1951adf`
- Push-Status: erfolgreich (`git push -u origin feature/quality-improvements`)
- Remote-Verifikation: `git rev-parse HEAD` == `git rev-parse origin/feature/quality-improvements`
  (`695228d7c5e2afc7142a204ec183ef05d1951adf`, Übereinstimmung bestätigt);
  zusätzlich per `gh api repos/Leon83858/RAW_Importer/contents/...` den
  Blob-Hash der geänderten Datei auf dem Remote-Branch abgefragt
  (`5f7ee6614c702b241ae5c252f5fd3717b9929d5c`), identisch mit dem lokalen
  `git diff`-Blobhash.

### GitDiagram
- Aktualisierungsstatus: Diagramm bezieht sich auf `main`, nicht auf
  Feature-Branches; eine reine Formatierungsänderung auf einem
  ungemergten Branch hat keine Auswirkung auf die Architekturdarstellung.
  Keine erneute Prüfung für diesen Patch nötig/aussagekräftig.
- Erkannte Architekturänderungen: keine (Patch ändert keine Struktur).
- Festgestellte Abweichungen: siehe [`AUDIT.md`](../Zyklus%2001/AUDIT.md) §4 (fehlender Knoten für
  `ScanProgress.tsx`) – unabhängig von diesem Patch, vorbestehend.

### Risiken
- Keine funktionalen Risiken durch diesen Patch (reine Formatierung,
  durch vollständigen Testlauf abgesichert).
- `src-tauri/gen/` liegt weiterhin unverfolgt im Arbeitsbaum (von
  `build.rs` erzeugte Tauri-Schema-Dateien); bewusst nicht committet.
- Der Branch wurde noch **nicht** mit `main` gemerged (laut Masterprompt
  §9 keine Direkt-Commits/Merges auf `main` ohne ausdrückliche Freigabe).
  Ein Pull Request wäre der nächste Schritt, wurde hier aber nicht
  automatisch erstellt, um keine ungefragte GitHub-Aktion (PR-Erstellung)
  ohne Rückmeldung des Nutzers auszuführen.

### Nächster Patch
P2 aus [`AUDIT.md`](../Zyklus%2001/AUDIT.md): entweder (a) einen CI-Workflow für
fmt/clippy/test/lint/build auf Pull Requests ergänzen, oder (b) die im
Code referenzierten Dokumente `ARCHITECTURE.md`, `TESTING.md`,
`CHANGELOG.md`, `FEATURE_PARITY.md` ins GitHub-Repository übernehmen
(sie existieren bereits außerhalb des Repos und könnten übertragen statt
neu geschrieben werden). Beides erfordert vorab eine kurze Abstimmung mit
dem Nutzer, da (a) eine neue Workflow-Datei potenziell einen erweiterten
Token-Scope (`workflow`) zum Pushen braucht und (b) eine inhaltliche
Entscheidung ist, welche der vorhandenen externen Dokumente als
maßgeblich übernommen werden sollen.

## Zyklus 2

### Zusammenfassung
P1-Fix für den bekannten Import-Fortschrittsfehler: Die Oberfläche zeigte
bereits 100 % Fortschritt, während die Anwendung im Hintergrund noch
sichtbar länger brauchte, bis der Import tatsächlich als abgeschlossen
galt. Ursache, Architekturtrennung, expliziter `Finalizing`-Zustand und
Regressionstests wurden vollständig umgesetzt und geprüft.

### Ursachenanalyse (Ablauf `EngineEvent::Bytes` → `FileFinished` → `SessionSnapshot`)
1. `copier::copy_file` meldet Fortschritt über `on_bytes`/`EngineEvent::Bytes`
   **während** des Lese-/Schreib-Loops – also **bevor** `fsync`,
   Quell-Identitätsprüfung, `mtime`-Setzen und das atomare
   `platform::rename_noreplace` für dieselbe Datei abgeschlossen sind.
   Die Fortschrittsanzeige im Frontend (`ProgressView.tsx`, `percent =
   bytes_done / bytes_total`) erreicht dadurch 100 %, sobald der letzte
   Byte-Chunk gelesen wurde – nicht erst, wenn die Datei sicher fertig
   geschrieben ist.
2. `engine::run_import_with_history` (vor dem Patch) kopierte **alle**
   Dateien (`run_import_inner`, parallelisiert über `thread::scope`) und
   schrieb **danach, in derselben Funktion**, das komplette Session- und
   Datei-Ergebnis in einem SQLite-Transaktions-Write
   (`history.record_session`) – ein Bulk-Write über alle Dateien, ohne
   jede Fortschrittsrückmeldung.
3. `session::ImportSession::run()` wartete auf die **gesamte** obige
   Funktion (Kopieren **und** History-Schreiben) und wechselte **erst
   danach** den Zustand von `Importing` zu `Completed` /
   `CompletedWithErrors` / `Cancelled`. Zwischen „letztes `FileFinished`
   verarbeitet, Fortschritt 100 %" und „`Completed`-Snapshot gesendet" lag
   also unsichtbar: der Abschluss der letzten Datei-Finalisierung
   (`fsync`/Umbenennen) **und** der komplette, mit der Dateianzahl
   skalierende History-Bulk-Write – ohne jede Zustandsänderung, die die
   Oberfläche hätte anzeigen können.
4. Reproduziert durch neue, deterministische Tests (siehe unten), u. a.
   `engine::tests::large_file_reports_incremental_byte_progress_before_finishing`
   (beweist: `Bytes`-Summe erreicht 100 %, bevor `FileFinished` eintrifft)
   und `session::tests::many_small_files_pass_through_finalizing_with_full_progress_before_completed`
   (beweist: vor dem Patch wäre hier keine Zustandsänderung zwischen
   100 %-Fortschritt und `Completed` beobachtbar gewesen).

**Haupt-Fundstelle:** nicht ein einzelner Bug, sondern ein fehlendes
Architekturkonzept – es gab keinen Zustand für „Dateien fertig
übertragen, Ergebnisse werden noch persistiert".

### Implementierte Lösung
1. **Architekturtrennung** (`crates/core/src/engine.rs`):
   `run_import_with_history` überträgt jetzt **ausschließlich** Dateien
   (inkl. Hash-Preflight für Duplikaterkennung) und gibt eine
   `RunSummary` zurück, **ohne** etwas zu persistieren. Eine neue,
   eigenständige Funktion `record_import_history` übernimmt den
   bisherigen Bulk-Write (ein `HistorySession`-Datensatz + ein
   `HistoryFile`-Datensatz je Datei, eine Transaktion). Der Aufrufer
   entscheidet jetzt selbst, *wann* zwischen beiden Phasen eine
   Zustandsmeldung erfolgt. `ImportRunError::HistoryWrite` entfällt, da
   die Transfer-Phase keine History-Schreibfehler mehr erzeugen kann.
2. **Expliziter `Finalizing`-Zustand** (`crates/core/src/state.rs`):
   neuer `ImportState::Finalizing` (zählt als „busy" – nicht abbrechbar,
   nicht zurücksetzbar) und `Command::Finalize`. Die direkten Übergänge
   `Importing|Pausing → Completed/CompletedWithErrors` wurden entfernt;
   `Completed`, `CompletedWithErrors` und `Cancelled` sind jetzt
   **ausschließlich** über `Finalizing` erreichbar
   (`Importing|Pausing|Cancelling → Finalizing → {Completed,
   CompletedWithErrors, Cancelled}`). Die erschöpfende
   Transitionstabellenprüfung wurde von 38 auf 41 gültige Übergänge
   aktualisiert und durch zwei neue gezielte Tests ergänzt
   (`completed_is_only_reachable_through_finalizing`,
   `cancelled_import_is_finalized_before_becoming_cancelled`).
3. **`ImportSession::run()`** (`crates/core/src/session.rs`): nach dem
   reinen Datei-Transfer wird zunächst in `Finalizing` gewechselt (inkl.
   Löschen der zuletzt kopierten Datei aus der Fortschrittsanzeige) und
   das Frontend benachrichtigt – **erst danach** wird
   `record_import_history` aufgerufen. Ob am Ende `Completed`,
   `CompletedWithErrors` oder `Cancelled` gemeldet wird, entscheidet die
   neue, pur-funktionale Hilfsfunktion `finish_command(end,
   history_write_failed)`: ein fehlgeschlagener History-Write erzwingt
   immer `CompletedWithErrors`, nie ein stillschweigendes `Completed`
   (Zusatzanforderung „Completed nur nach Erfolg" bereits vorher
   größtenteils erfüllt, jetzt zusätzlich isoliert testbar).
4. **Aus dem Code-Review behobener, vorbestehender Fund**: Das
   Schreiben des `SessionFinished`-Journal-Eintrags geschah *nach*
   Freigabe des internen Locks – ein nebenläufiger `snapshot()`/
   `session_state`-Aufruf konnte dadurch (sowohl vor als auch nach
   diesem Patch, siehe unten) kurzzeitig einen Terminalzustand sehen,
   bevor das Recovery-Journal ihn widerspiegelte. Da dieser Code in
   diesem Zyklus ohnehin umgebaut wurde, wurde der Journal-Write in
   **beide** Codepfade (Preflight-Fehler und normaler Abschluss) in
   denselben Lock-Block verschoben, der auch den Zustandsübergang
   vornimmt; dadurch ist die Sichtbarkeits-Reihenfolge jetzt garantiert
   konsistent.
5. **Frontend**: `"finalizing"` im generierten `ImportState`-Union
   (ts-rs), i18n-Strings für de/en/fr/nl (`nlBE` erbt von `nl`), in den
   `RUNNING`-Mengen in `App.tsx`/`ProgressView.tsx` ergänzt; der
   Abbrechen-Button wird während `finalizing` ausgeblendet (von dort ist
   `Cancel` kein gültiger Übergang mehr).

### Code Review (unabhängige Zweitprüfung vor dem Commit)
Ein `rubber-duck`-Review-Agent hat den vollständigen Diff geprüft. Drei
Funde, alle bewertet und dokumentiert statt stillschweigend übernommen:

- **Behoben** (s. Punkt 4 oben): Terminalzustand vor Journal-Schreiben
  extern sichtbar – war bereits im alten Code so vorhanden (per `git
  show` am Originalcode verifiziert), aber eng genug mit dieser
  Änderung verzahnt, um es jetzt mitzubehen.
- **Nicht behoben, bewusst dokumentiert (Restrisiko)**: Byte-Fortschritt
  für die *letzte* Datei kann 100 % erreichen, bevor deren eigener
  `fsync`/Umbenennen-Schritt (und damit ihr `FileFinished`) abgeschlossen
  ist – diese Lücke ist pro Datei begrenzt (nicht mit der Dateianzahl
  skalierend) und bestand unverändert bereits vor diesem Patch; sie ist
  nicht die vom Nutzer gemeldete, mit der Sitzungsgröße skalierende
  Verzögerung (die durch den Bulk-History-Write verursacht wurde und mit
  diesem Patch behoben ist). Eine vollständige Behebung würde das
  Streaming-Fortschrittsmodell in `copier.rs` grundlegend ändern (Bytes
  erst nach Finalisierung statt während des Lesens melden) und wäre ein
  eigenständiges, über diesen Bugfix hinausgehendes Vorhaben.
- **Nicht behoben, bewusst dokumentiert (vorbestehendes, benignes
  Race)**: Ein sehr spät eintreffender Abbruchwunsch, der erst
  ankommt, nachdem die Engine das Kopieren bereits regulär
  abgeschlossen hat, kann weiterhin zu `Completed` statt `Cancelled`
  führen (der Import war zu diesem Zeitpunkt schlicht bereits fertig).
  Dieses Verhalten bestand identisch im Originalcode (gleiche
  Bedingung `inner.state != Cancelling` vor dem alten direkten
  `Finish`-Übergang) und wird durch diesen Patch weder verschlechtert
  noch behoben; eine Änderung (rückwirkendes Abbrechen bereits fertiger
  Importe) wäre eine eigenständige Verhaltensentscheidung außerhalb
  dieses Bugfixes.

### Änderungen
- `crates/core/src/state.rs`: neuer `ImportState::Finalizing`,
  `Command::Finalize`, aktualisierte Übergangstabelle (41 statt 38
  gültige Übergänge), 3 neue Tests, 1 angepasster bestehender Test
  (`happy_path`).
- `crates/core/src/engine.rs`: `run_import_with_history` auf reinen
  Dateitransfer reduziert; neue Funktion `record_import_history`;
  `ImportRunError::HistoryWrite` entfernt; 6 neue Tests.
- `crates/core/src/session.rs`: `run()` umgebaut (Finalizing-Übergang,
  getrennter History-Write, Journal-Reihenfolge-Fix); neue reine
  Hilfsfunktion `finish_command`; neue Hilfsfunktion `finish_journal`;
  6 neue Tests.
- `src/app/App.tsx`, `src/features/import/ProgressView.tsx`: `"finalizing"`
  in den `RUNNING`-Mengen; Abbrechen-Button während `finalizing`
  ausgeblendet.
- `src/i18n/{de,en,fr,nl}.ts`: neuer `states.finalizing`-Eintrag
  (`nlBE.ts` erbt von `nl.ts`, keine Änderung nötig).

### Behobene Probleme
- Import-Fortschritt zeigte 100 %, während die Anwendung im Hintergrund
  noch (teils spürbar lange) mit History- und Journal-Persistierung
  beschäftigt war, ohne dass dies der Oberfläche mitgeteilt wurde.
- `Completed` war zuvor zwar bereits faktisch an einen erfolgreichen
  History-Write gekoppelt (siehe [`AUDIT.md`](../Zyklus%2001/AUDIT.md)-Vorprüfung), aber nicht als
  eigenständige, testbare Entscheidung ausgedrückt; jetzt isoliert in
  `finish_command` geprüft.
- Pre-existing Race zwischen Zustandsänderung und Journal-Schreiben
  (siehe Code-Review oben) geschlossen.

### Tests
Alle Prüfungen tatsächlich ausgeführt, keine Behauptung ohne Ausführung:

| Prüfung | Befehl | Ergebnis |
|---|---|---|
| Formatierung | `cargo fmt --all -- --check` | ✅ sauber |
| Lints | `cargo clippy --workspace --all-targets --all-features -- -D warnings` | ✅ keine Warnungen (nur bekannte, harmlose `ts-rs`-Makro-Hinweise) |
| Rust-Unit-Tests | `cargo test --workspace` | ✅ 97 bestanden, 0 fehlgeschlagen (85 vorher + 12 neu) |
| Flakiness-Check | `cargo test -p raw-importer-core` 8× komplett + `-- session:: engine::` 15× gezielt | ✅ 23 Wiederholungen, durchgehend 0 Fehlschläge |
| TS-Typprüfung | `npm run check:types` (inkl. `npm run types:generate`) | ✅ sauber, `"finalizing"` korrekt im generierten Union-Typ |
| Lint (Frontend) | `npm run lint` | ✅ sauber |
| Build | `npm run build` | ✅ erfolgreich |

Neue Regressionstests (12, siehe Anforderung 6 des Arbeitsauftrags):

| Anforderung | Test(s) |
|---|---|
| Große Dateien | `engine::tests::large_file_reports_incremental_byte_progress_before_finishing`, `session::tests::large_file_reaches_full_byte_progress_before_finalizing_and_completed` |
| Viele kleine Dateien | `engine::tests::copies_many_small_files_and_counts_them_all`, `session::tests::many_small_files_pass_through_finalizing_with_full_progress_before_completed` |
| Parallele Verarbeitung | `engine::tests::parallel_workers_process_every_file_exactly_once`, `session::tests::parallel_import_completes_with_every_file_copied` |
| Hashing (Inhalts-Duplikaterkennung) | `engine::tests::content_duplicate_detection_skips_identical_file_before_copy` |
| History-Fehler | `engine::tests::record_import_history_rejects_a_duplicate_session_id`, `session::tests::history_write_failure_never_reports_plain_completed` |
| Journal-Fehler | `session::tests::unusable_journal_path_fails_the_session_before_touching_files` *(deckt den Journal-kann-nicht-geöffnet-werden-Fall ab; ein Fehler eines bereits offenen Journals beim Schreiben *während* des Laufs wurde nicht dynamisch erzwungen – siehe Begründung im Testkommentar; das bestehende „loggen und weiterlaufen"-Verhalten dafür ist durch Code-Review, nicht durch einen dynamischen Test, abgesichert)* |
| Abbruch | `engine::tests::cancellation_stops_further_files_and_ends_the_run_as_cancelled`, `session::tests::cancelling_still_finalizes_and_ends_cancelled_not_completed` |

Bestehende Funktionalität nicht beeinträchtigt: alle 85 zuvor
bestehenden Tests laufen unverändert weiter durch; `destination.rs`,
`duplicates.rs`, `copier.rs`, `paths.rs`, `history.rs`, `journal.rs`,
`settings.rs`, `formats.rs`, `metadata.rs`, `platform.rs`, `updates.rs`
wurden nicht verändert.

### GitHub
- Branch: `feature/quality-improvements` (bereits vorhanden aus Zyklus 1)
- Commit-SHA: `bc034385c8d21622fab118dc600d580b4b44485f`
- Push-Status: erfolgreich (`git push`, Fast-Forward
  `c9b6cd7..bc03438`)
- Remote-Verifikation:
  - `git rev-parse HEAD` == `git rev-parse origin/feature/quality-improvements`
    (`bc034385c8d21622fab118dc600d580b4b44485f`, Übereinstimmung bestätigt)
  - `gh api repos/Leon83858/RAW_Importer/branches/feature/quality-improvements`
    bestätigt denselben Commit auf GitHub selbst (nicht nur über den
    lokalen Git-Remote-Tracking-Branch)
  - `gh api .../contents/crates/core/src/session.rs?ref=feature/quality-improvements`
    liefert denselben Blob-Hash (`0f4e5ed4d5d68a83a60b442e2662d23e16cb3abf`)
    wie `git rev-parse HEAD:crates/core/src/session.rs` lokal
  - `main` bestätigt unverändert bei `09e652b7655d070cf1c4a187b724782a35f5796b`
    (kein Direkt-Commit, kein Merge, keine Force-Push-Aktion)

### GitDiagram
- Die Architektur hat sich inhaltlich verändert (neue
  `Finalizing`-Zustandslogik, neue Funktion `record_import_history`),
  allerdings **ausschließlich auf dem Feature-Branch**, nicht auf
  `main`. GitDiagram analysiert den **Default-Branch** (`main`) des
  Repositories; eine erneute GitDiagram-Prüfung für einen ungemergten
  Feature-Branch ist **nicht möglich/nicht aussagekräftig** und wurde
  deshalb **nicht durchgeführt** – dies wird hier ausdrücklich als
  *nicht verfügbar*, nicht als „geprüft und unverändert", gekennzeichnet
  (Masterprompt §4.5: keine nicht verfügbare Prüfung als erfolgreich
  ausgeben).
- Sobald dieser Branch nach `main` gemerged wird, ist eine erneute
  GitDiagram-Prüfung erforderlich und sollte insbesondere zeigen, dass
  `state.rs`/`engine.rs`/`session.rs` weiterhin korrekt verlinkt sind
  (keine neuen Dateien entstanden, nur Logik innerhalb bestehender
  Dateien geändert – daher wird das Diagramm strukturell voraussichtlich
  unverändert bleiben, auch nach einem Merge).

### Risiken
- Zwei vom Code-Review identifizierte Rand-Fälle bleiben bewusst
  bestehen (siehe „Code Review" oben): die Datei-lokale
  Fortschritt-vs-Fertigstellung-Lücke für die jeweils letzte Datei, und
  das benigne Spät-Abbruch-Race. Beide sind klein, vorbestehend und
  nicht Gegenstand der gemeldeten Beschwerde.
- Journal-Schreibfehler *während* eines laufenden Imports (nach
  erfolgreichem Öffnen) bleiben wie im Originalcode nicht-fatal
  („loggen und weiterlaufen"); dieses Verhalten wurde nicht durch einen
  neuen dynamischen Test erzwungen (siehe Tests-Tabelle), da ein
  deterministischer, plattformübergreifender Weg, einen laufenden
  Dateischreibfehler ohne Rennbedingung zu erzwingen, im verfügbaren
  Zeitrahmen nicht gefunden wurde.
- Branch weiterhin nicht gemerged, kein Pull Request automatisch
  erstellt (siehe Zyklus 1, gleiche Begründung: keine ungefragte
  GitHub-Aktion ohne Rückmeldung des Nutzers).

### Nächster Patch
- Offene P2-Punkte aus Zyklus 1 (CI-Workflow, Dokumentübernahme)
  weiterhin offen, siehe [`AUDIT.md`](../Zyklus%2001/AUDIT.md).
- Falls gewünscht: Pull Request für `feature/quality-improvements`
  erstellen, damit beide Zyklen regulär nach `main` gemerged und die
  GitDiagram-Prüfung dann sinnvoll nachgeholt werden kann.

## Zyklus 3

### Zusammenfassung
CI wurde auf `feature/quality-improvements` eingerichtet. Der Workflow ist
auf dem Remote vorhanden; sein erster Lauf hat einen plattformspezifischen
Windows-Clippy-Befund aufgedeckt. Der Fehler wurde zusammen mit den bei der
erneuten Qualitätsprüfung gefundenen Finalisierungsproblemen behoben. Die
externen Architektur-, Test-, Feature-Paritäts- und Changelog-Dokumente
wurden auf einem separaten lokalen Dokumentations-Branch abgeglichen. Der
Dokumentations-Repository hat kein Remote, daher ist dessen Push nicht
möglich; diese Einschränkung wird nicht als erfolgreiche Remote-Prüfung
ausgegeben.

`main` wurde nicht verändert; es wurde kein Release erstellt.

### CI-Patch
- `.github/workflows/ci.yml` wurde in `fb24f78fe78beb9e60b8236cb21bbd3683b19cbc`
  committed und auf den Feature-Branch gepusht.
- Läuft für Pull Requests nach `main`, Pushes auf `main` und `feature/**`
  sowie manuell. Der Workflow deckt Rust fmt, Workspace-Clippy und
  Workspace-Tests auf Ubuntu, Core-Clippy/-Tests auf macOS und Windows
  sowie Frontend-Lint und Build ab. Rust-/npm-Abhängigkeiten werden
  gecacht; redundante Frontend-Typchecks und vollständige
  Tauri-Workspace-Builds auf mehreren Plattformen werden vermieden.
- Remote-Lauf `48504771452` (Commit `fb24f78`): Ubuntu-Workspace,
  macOS-Core und Frontend bestanden; Windows-Core-Clippy scheiterte an
  `needless_bool` in `platform.rs`. Der Ausdruck wurde vereinfacht.
- Remote-Lauf nach dem Fix `48506176389` (Commit `324f07c`): **alle vier
  Jobs bestanden** — Ubuntu-Workspace, macOS-Core, Windows-Core und
  Frontend. Ubuntu führte 133 Tests aus, darunter den Linux-only
  `/dev/full`-Test für den finalen Journal-Append. Die erfolgreichen
  Windows-Clippy- und Test-Schritte bestätigen den zuvor fehlgeschlagenen
  plattformspezifischen Check.
- GitHub meldet für `actions/checkout@v4` und `actions/setup-node@v4` eine
  Node-20-Deprecation-Warnung (Runner erzwingt derzeit Node 24); sie hat
  den erfolgreichen Lauf nicht beeinträchtigt.

### Erneute Qualitätsprüfung und Änderungen
- `crates/core/src/platform.rs`: Windows-Clippy-Fund aus dem ersten
  Workflow-Lauf behoben, ohne die Unix-Fehlercodes oder den Fallback zu
  ändern.
- `crates/core/src/session.rs`: Fehler von Worker-Journal-Events werden
  im `ImportResult` sichtbar und werten einen ansonsten sauberen Lauf zu
  `CompletedWithErrors` ab. `SessionFinished` wird vor dem
  Terminal-Snapshot angehängt. Scheitert dieser finale Append nach
  erfolgreicher History-Persistierung, wird auch der History-Status auf
  `completed_with_errors` korrigiert; Fehler bei dieser Korrektur werden
  explizit als History-Fehler zurückgegeben.
- `crates/core/src/history.rs`: `update_session_status` ergänzt,
  einschließlich eines expliziten Fehlers für unbekannte Session-IDs.
- `src/features/import/ProgressView.tsx`: laufender Transfer bleibt bei
  höchstens 99 %, damit auch `aria-valuenow` nicht vorzeitig auf 100
  rundet; Finalizing kann 100 % zeigen. Journal-Fehler werden angezeigt
  und `completed_with_errors` wird in der Ergebnisüberschrift dargestellt.
- `src/i18n/{types,de,en,fr,nl}.ts`: lokalisierte Journal-Fehlermeldung
  in allen gepflegten Katalogen.
- `crates/core/src/state.rs`: veralteter Kommentar korrigiert; die
  Zustandsmaschine hat 41 gültige Übergänge.

### Code Review
Ein unabhängiger Code-Review-Agent fand zunächst, dass der Linux-Test mit
`/dev/full` bereits beim ersten `SessionStarted`-Append fehlschlagen
würde und deshalb keinen Finalisierungsfehler simulierte. Der Test wurde
daraufhin präzisiert: Er prüft direkt den finalen Journal-Append und
dessen Abwertung der `Completed`-Entscheidung. Der separate
History-Test prüft die Statuskorrektur sowie den Fehler für eine
unbekannte Session-ID. Der `/dev/full`-Test ist kein behaupteter
End-to-End-Test; die integrierte Orchestrierung wurde zusätzlich anhand
des vollständigen Session-Ablaufs im Code reviewed.

### Dokumentation und Architekturabgleich
- Überprüfte Dokumente: `dokumente & Assets/docs/ARCHITECTURE.md`,
  `dokumente & Assets/docs/TESTING.md`,
  `dokumente & Assets/docs/FEATURE_PARITY.md` und `CHANGELOG.md`.
- Aktualisiert wurden der `Finalizing`-Ablauf, die 41 Übergänge,
  `scan-progress`/`ScanProgress.tsx`, die getrennte Transfer- und
  History-Persistierung, der CI-Umfang sowie die noch ausstehenden
  UI-/Recovery-Funktionen. `CHANGELOG.md` erhielt ausschließlich einen
  klar als **Unreleased** gekennzeichneten Eintrag; veröffentlichte
  Releases wurden nicht verändert.
- Diese Dokumente liegen absichtlich außerhalb des GitHub-Quellcode-Repo
  (siehe `DOKUMENTATIONS_AENDERUNGEN.txt`). Der übergeordnete lokale
  Repository-Branch `docs/quality-cycle-3` wurde von `main` angelegt;
  Dokumentations-Commit:
  `fbd4b68b270bb6b767dcc836272b03c7ba1b5944`. Dessen Repository hat
  kein Git-Remote. Daher ist der externe Dokumentations-Push nicht
  möglich. Die Änderungen bleiben lokal auf diesem Nicht-`main`-Branch
  und werden nicht in das Quellcode-Repo kopiert.
- GitDiagram live abgerufen am 2026-12-10:
  <https://gitdiagram.com/Leon83858/RAW_Importer>. Das aktuelle
  Default-Branch-Diagramm enthält den zuvor fehlenden `ScanProgress.tsx`-
  Knoten und die Kante von `App.tsx` zur Scan-Fortschrittsansicht. Der
  Abgleich mit `App.tsx`, `ipc.ts` und dem Tauri-`scan-progress`-Event
  bestätigt diese Verknüpfung. GitDiagram zeigt `main`, nicht den
  ungemergten Feature-Branch; es bestätigt daher nicht die dortige
  `Finalizing`-Änderung. Die Änderungen dieses Zyklus ergänzen keine
  Moduldateien oder neuen Modulgrenzen; der Feature-Branch wurde nicht
  als vollständig diagramm-verifiziert ausgegeben.

### Lokale Prüfungen
Nach den Code-Änderungen wurden die folgenden Prüfungen erfolgreich
ausgeführt:

| Prüfung | Befehl | Ergebnis |
|---|---|---|
| Format | `cargo fmt --all -- --check` | ✅ |
| Rust-Lint | `cargo clippy --workspace --all-targets --all-features -- -D warnings` | ✅ |
| Rust-Tests | `cargo test --workspace --all-features` | ✅ 132 bestanden, 0 fehlgeschlagen |
| Frontend Build und Typen | `npm run build` | ✅ ts-rs, TypeScript und Vite |
| Frontend Lint | `npm run lint` | ✅ |
| Whitespace | `git diff --check` | ✅ |

Der Linux-only `/dev/full`-Test kann auf der lokalen macOS-Umgebung nicht
ausgeführt werden; er bestand im Ubuntu-GitHub-CI-Lauf. `src-tauri/gen/`
wurde durch die Tauri-Buildskripte erzeugt und vor dem Commit entfernt.

### Git und Remote
- CI-Workflow-Commit `fb24f78` ist auf dem Feature-Branch remote
  verifiziert (GitHub-Run `48504771452` dokumentiert den oben genannten
  Windows-Clippy-Fehler).
- Code-Fix und Bericht wurden in `324f07c7fe5848c84f0f627602e258749ce1717a`
  committed und auf `feature/quality-improvements` gepusht. Der neue
  GitHub-CI-Lauf `48506176389` bestand vollständig.
- GitHub-API, lokales `HEAD` und `origin/feature/quality-improvements`
  bestätigten nach dem Code-Push denselben SHA
  (`324f07c7fe5848c84f0f627602e258749ce1717a`). Der Remote-Blob von
  `crates/core/src/session.rs` entsprach ebenfalls dem lokalen Commit.
- Der Bericht-Follow-up `22993fb0ab3f3064271922d33f5511ce90781710`
  wurde ebenfalls gepusht; GitHub-API und beide lokalen Ref-SHAs stimmten
  überein. Der dadurch ausgelöste dokumentations-only CI-Lauf
  `48506678381` bestand ebenfalls mit allen vier Jobs.
- `main` blieb unverändert bei
  `09e652b7655d070cf1c4a187b724782a35f5796b`. Der Bericht wurde mit
  dem externen Dokumentationsabgleich im Feature-Branch nachgeführt.
- Der externe Dokumentations-Branch hat keinen Remote; es gibt dafür
  keinen Push- oder Remote-Verifikationsstatus.

## Zyklus 4

Der gezielte Reliability- und Recovery-Audit bestätigte und behob das
Abbruch-Race direkt nach dem letzten Kopiervorgang sowie das
History/Journal-Fenster bei Prozessabbruch. Zusätzlich wurden Journal-Replay,
No-Replace-Dateifinalisierung und Directory-Sync-Fehlerbehandlung gehärtet.
Deterministische Tests decken Abbruch, idempotente Startup-Reconciliation,
offene Recovery-Dateien und injizierte `FileStarted`-/`FileFinished`-
Journalfehler ab. Lokale Rust-Prüfungen bestanden mit 145 Tests; Frontend-Lint
und Build bestanden. Der Patch-3-Commit
`54d51bbd457b5ad8439278b7f67b1be7b0a50ccc` ist auf dem Feature-Branch remote
verifiziert; sein GitHub-CI-Lauf `48511879109` bestand vollständig mit allen
vier Jobs (Windows-Core, macOS-Core, Ubuntu-Workspace und Frontend).

Temporäre `.part`-Dateien können nach einem Prozessabbruch bestehen bleiben.
Recovery meldet nur eindeutig zuordenbare Dateien und löscht sie nicht
automatisch; auch ein Rename unmittelbar vor einem Sync-Fehler kann eine
physisch vorhandene, aber noch nicht als erfolgreich bestätigte Zieldatei
hinterlassen. Diese konservativen Grenzen und die genaue Prüfungs- und
Commit-Historie sind in [CYCLE_4_REPORT.md](../Zyklus%2004/CYCLE_4_REPORT.md) dokumentiert.
Es gab keine Architekturgrenzenänderung, daher wurde GitDiagram nicht erneut
geprüft. `main` und Releases blieben unangetastet.

## Zyklus 5

Der UX- und Accessibility-Audit sowie die priorisierten Korrekturen sind
abgeschlossen. Neben dem bereits behobenen Kontrastproblem wurden Dialog-
Fokusführung, reduzierte Bewegung und Scan-Live-Regionen verbessert. Der
Options-Persistenz-Patch speichert Änderungen sofort und serialisiert
vollständige Settings-Snapshots, damit ältere Schreibvorgänge neuere Optionen
nicht überschreiben. Scan-Pfade werden mit zwischenzeitlichen Einstellungen
zusammengeführt. Speicher- und native UI-Anwendungsfehler bleiben getrennt
sichtbar, bis die jeweilige Operation erfolgreich ist.

Lokale Rust-Formatierung, Clippy, Tests, Frontend-Lint und Build bestanden.
Der unabhängige Abschlussreview fand keine wesentlichen Probleme. Commit
`94092980652278e44ad90c43e02621dd98168a60` wurde auf
`feature/quality-improvements` gepusht; lokaler HEAD und Remote-Branch-SHA
stimmen überein. GitHub-CI-Lauf
[48522871648](https://github.com/Leon83858/RAW_Importer/actions/runs/48522871648)
bestand mit allen vier Jobs. Die detaillierte Audit-, Patch- und
Prüfhistorie steht in [CYCLE_5_REPORT.md](../Zyklus%2005/CYCLE_5_REPORT.md).

Es wurden keine Architekturgrenzen geändert; GitDiagram wurde deshalb nicht
erneut abgerufen und nicht als geprüft ausgegeben. Ein Frontend-E2E-Test-
Harness ist weiterhin nicht vorhanden; Audio-Feedback blieb optional und
wurde nicht implementiert. `main`, Releases und Force-Pushes blieben
unangetastet.

## Zyklus 6 – Audit

Das Zyklus-6-Audit wurde vor Produktänderungen abgeschlossen. Branch
`feature/quality-improvements` steht lokal und remote auf
`01c4e6996b24c410699694a73fe76714117e33e7`; der Worktree war sauber.
Lokale Rust-Formatierung, Clippy, 146 Rust-Tests, Frontend-Lint und Build
bestanden. Der letzte Remote-CI-Lauf `48523373851` bestand mit allen vier
Jobs.

Offen sind eine kritische, nur in Dev-Werkzeugen liegende `cross-spawn`-
Advisory, sieben moderate npm-Dev-Dependency-Befunde, fehlende Frontend- und
native Tauri-E2E-Tests, nicht reproduzierbare historische Benchmarks sowie
unsignierte Installer. `npm audit --omit=dev` meldet keine Produktions-
Schwachstellen. Ein Rust-Dependency-Audit war mangels `cargo audit`/`cargo
deny` nicht möglich und wird nicht als sauber bewertet.

Der priorisierte Maßnahmenplan beginnt mit dem gezielten Dev-Dependency-
Fix; danach folgen getrennte Frontend-/native E2E-Schichten, optionales
Audio, ein reproduzierbares Benchmark-Harness und die Dokumentations-
Aktualisierung. Keine Implementierung wurde vor Erstellung des Audits
vorgenommen. Details und Grenzen sind in [CYCLE_6_AUDIT.md](../Zyklus%2006/CYCLE_6_AUDIT.md)
dokumentiert. Die frühere Historie dieses kumulativen Berichts bleibt
unverändert erhalten.

### Zyklus 6 – Folgeaudit nach Patches 1 und 2

Der Baseline-Audit in `CYCLE_6_AUDIT.md` bezog sich auf `01c4e69`. Seitdem
wurden auf dem Feature-Branch zwei separat gepushte und durch CI geprüfte
Patches abgeschlossen:

- `feb12704966b29d07c89c7f4d0dcb59675e5ae69`: npm-Advisories behoben;
  `npm audit` meldet aktuell 0 Befunde. CI-Lauf `48528065462` bestand.
- `85d8a3ad3f2a54a6537becb3f6fef74067c88edd`: Frontend-Testschicht
  ergänzt; vier Vitest-Tests bestehen. CI-Lauf `48529738690` bestand.

Lokale Rust-Formatierung, Clippy, 146 Workspace-Tests, Frontend-Tests,
ESLint und Build wurden auf `85d8a3a` erneut erfolgreich ausgeführt.

Die aktuelle `cargo audit`-Nachprüfung fand fünf offene RustSec-Advisories:
`cookie 0.18.2`, drei Advisories für `serde_json 1.0.154` und eine für
`url 2.5.8`; Details, transitive Abhängigkeiten und der aktualisierte
Maßnahmenplan stehen in [CYCLE_6_AUDIT.md](../Zyklus%2006/CYCLE_6_AUDIT.md) §10. Zusätzlich bleiben zehn
RustSec-Warnungen, darunter die Linux-`glib`-Unsoundness und unmaintained-
Abhängigkeiten. Dependabot-Alerts sind für das Repository deaktiviert.

Noch nicht umgesetzt sind native Tauri-E2E, Audio-Feedback und ein
reproduzierbares Benchmark-Harness. Die externe Dokumentation liegt nicht im
Zielrepository und wird nicht aus dem äußeren Dokumentationsrepository
übernommen. `CYCLE_6_REPORT.md` wird beim Abschluss des Zyklus erstellt;
dieser Zwischenstand behauptet keine vollständige Release Readiness.

### Zyklus 6 – Abschluss nach E2E-, Audio- und Benchmark-Patches

Der Audit- und Maßnahmenplan aus `CYCLE_6_AUDIT.md` wurde umgesetzt und
anschließend erneut lokal geprüft. Die zuvor offene P1-Dev-Dependency-
Advisory ist behoben: `npm audit` meldet 0 Befunde; auch der aktuelle
`cargo audit` fand unter 517 Dependencies 0 Vulnerabilities. Sechs
RustSec-Warnungen bleiben sichtbar dokumentiert.

Auf `feature/quality-improvements` wurden diese getrennten Implementierungen
gepusht:

- `78ac968467f6d4eee62aeb0a5835df46130177ba`, `57f0b8d462364c580cfdf34197c141b8c2b04781`
  und `7d933f85205ce9c6d7fdc77e642f75ab7e73f852`: isolierter nativer
  Tauri-E2E-Importpfad und Windows-2022-Runnerkorrektur.
- `e175f2b00d1c14193c583be22901d606e7cd68d6`: persistentes, standardmäßig
  ausgeschaltetes Audio-Feedback; Session-ID-Wiederherstellung für aktive
  Imports, vier Terminalausgänge, Deduplizierung und Audiofehlerisolation.
- `f8012c465f5759b2650ae966f7fef5c2d8f976e4`: reproduzierbares synthetisches
  Release-Benchmark-Harness und [`BENCHMARKING.md`](../Zyklus%2006/BENCHMARKING.md).

Alle drei Code-Patch-CI-Läufe bestanden vollständig: [48544958843](https://github.com/Leon83858/RAW_Importer/actions/runs/48544958843),
[48547262356](https://github.com/Leon83858/RAW_Importer/actions/runs/48547262356)
und [48548265843](https://github.com/Leon83858/RAW_Importer/actions/runs/48548265843).
Die nativen E2E-Jobs bestanden auf Ubuntu 22.04 und Windows 2022. macOS
erhält Core-CI, aber keinen nativen E2E-Nachweis.
Der Bericht-/README-Commit `645fad60cc192a36682d3075716adcbab06922b9`
bestand ebenfalls mit allen sechs Jobs in [48549072814](https://github.com/Leon83858/RAW_Importer/actions/runs/48549072814).

Lokale Rust-Formatierung, Clippy und Workspace-Tests (146 Core-Tests plus
1 Tauri-Shell-Test) bestanden. Frontend-Tests (8), Lint, TypeScript und
Produktionsbuild bestanden. `cargo audit` und beide npm-Audit-Modi meldeten
0 Vulnerabilities. Der Standard-Benchmark mit 1.000 synthetischen 64-Byte-
Dateien auf macOS 27.3 / Apple M4 maß 14.485 ms Dateiübertragung, 9 ms
Finalisierung und 4 ms für einen getrennten Bulk-History-Write; der einzelne
Lauf ist keine allgemeine Leistungszusage und nicht direkt mit den
historischen Cycle-5-Zahlen vergleichbar.

Die Dokumente `ARCHITECTURE.md`, `TESTING.md`, `CHANGELOG.md` und
`FEATURE_PARITY.md` sind im Zielrepository nicht vorhanden; Inhalte aus dem
äußeren Dokumentationsrepository wurden nicht übernommen. Die Änderung
ergänzt ein Feld in einem bestehenden Snapshot-Vertrag, aber keine
Architekturmodule. GitDiagram wurde nicht neu abgerufen und nicht als
geprüft markiert. Physische Audiowiedergabe, native macOS-E2E und
Installer-Signierung bleiben offene Grenzen. Der vollständige Abschluss
steht in [CYCLE_6_REPORT.md](../Zyklus%2006/CYCLE_6_REPORT.md), die Auditdetails in
[CYCLE_6_AUDIT.md](../Zyklus%2006/CYCLE_6_AUDIT.md).

Remote-Verifikation: der Remote-Branch wurde nach Code- und Bericht-Pushes
jeweils mit dem lokalen Branch abgeglichen; der Code-Patch-Endstand ist
`f8012c465f5759b2650ae966f7fef5c2d8f976e4`. `main`, Releases und Force-Pushes
wurden nicht verändert.


## Zyklus 7 – Final Hardening und Release Readiness

Audit: [CYCLE_7_AUDIT.md](../Zyklus%2007/CYCLE_7_AUDIT.md). Abschluss:
[CYCLE_7_REPORT.md](../Zyklus%2007/CYCLE_7_REPORT.md). Benchmarks:
[Zyklus 07/BENCHMARKING.md](../Zyklus%2007/BENCHMARKING.md).

Ausgangsstand war `1cee351` (Code `f8012c4`), lokal und remote synchron. Der
äußere Arbeitsordner ist ein separates Dokumentationsrepository und wurde
nicht verwendet.

Auf `feature/quality-improvements` gepushte Patches:

- `14e37cb`: CI-Job „Security audit“ (`cargo audit`, `npm audit` und
  `npm audit --omit=dev`, jeweils ohne Ignore-Liste).
- `921da0c`, `1ff5197`:
  - Benchmark-Harness mit den Lasten small, many-small, mixed und large;
  - Worker 1/2/4/8, Wiederholungen und Statistik;
  - History-Writes mit 1.000 und 10.000 Zeilen sowie Durability-Probe;
  - Workflow `benchmark.yml` für Linux, macOS und Windows;
  - Review-Befunde (2× P0) vor dem Push behoben.
- `d83a727`, `92a1d56`: Copier-Fehlertests für ausgeworfenes Ziel, gezogene
  Quelle, entzogene Schreibrechte, Unicode-Namen und überlange Temp-Namen.
- `0297ce4`:
  - nativer macOS-E2E über `tauri-plugin-wdio-webdriver`, optional, nur für
    macOS, nur im Feature `e2e-webdriver` und mit eigener
    E2E-Capability-Konfiguration;
  - semantische Journal- und History-Assertions auf allen Plattformen.
- `03b7733`: Tauri 2.13 (gtk 0.19, glib 0.22). Beseitigt RUSTSEC-2024-0429
  (glib, unsound) und RUSTSEC-2024-0370 (proc-macro-error); die
  npm-Tauri-Pakete wurden passend angehoben.

CI: alle Läufe erfolgreich, zuletzt
[48568318805](https://github.com/Leon83858/RAW_Importer/actions/runs/48568318805)
auf `03b7733`:

- 8/8 Jobs;
- native E2E auf `ubuntu-22.04`, `windows-2022` und `macos-latest`;
- 152 + 1 Workspace-Tests (Ubuntu), 151 Core-Tests (macOS), 142 Core-Tests
  (Windows);
- 0 Vulnerabilities und 4 unmaintained-Warnungen (`chrono`, `zbus_names`,
  `zvariant`, `zvariant_derive`).

Benchmark-Lauf
[48563151024](https://github.com/Leon83858/RAW_Importer/actions/runs/48563151024):
Bei kleinen Dateien machen die Durability-Syncs 39 % (Linux), 47 % (macOS)
und 68 % (Windows) der Transferzeit aus. Über 2 Worker hinaus gibt es keinen Gewinn mehr. Es gab
keine Optimierung und keine Änderung an Integritätsmechanismen.

Neue P3-Befunde:

- Dateinamen ab 217 Byte scheitern an der Länge des Temp-Namens.
- Ein ausgeworfenes Ziel meldet `SourceVanished`.

Release-Empfehlung: **CONDITIONALLY READY**. Bedingungen:

- signierte und notarisierte Installer;
- manueller Kamera-Karten-Import und Audiotest je Plattform;
- grüne CI auf dem Release-Commit.

`main`, Tags und Releases wurden nicht verändert.
