# Zyklus 4: Reliability, Recovery & Edge-Case Hardening

## Ergebnis

Der Zuverlässigkeits-Audit hat insbesondere einen Abbruch-Race zwischen dem
letzten `FileFinished` und dem Session-Abschluss sowie ein Recovery-Fenster
zwischen SQLite-History-Commit und `SessionFinished` im Journal bestätigt.
Beide Fälle sind behoben und durch deterministische Tests abgedeckt. Zusätzlich
wurden Journal-Schreibfehler, Journal-Replay, No-Replace-Finalisierung und
Verzeichnis-Sync-Fehler gehärtet. Bestehende Cycle-1-bis-3-Berichte bleiben in
[`PATCH_REPORT.md`](../00%20Gesamtverlauf/PATCH_REPORT.md) erhalten.

## Audit und Änderungen

### Transfer, Finalisierung und Abbruch

- Der angezeigte Kopierfortschritt bleibt vom Session-Abschluss getrennt:
  während des Transfers wird 100 % nicht vorzeitig gemeldet; `Finalizing`
  umfasst Datei- und Session-Finalisierung. `Completed` wird erst nach
  erfolgreicher Session-Finalisierung und erforderlicher Persistierung
  veröffentlicht.
- Die Entscheidung über Abbruch und der Übergang zu `Finalizing` werden unter
  demselben Session-Lock serialisiert. Ein akzeptierter Abbruch direkt nach
  dem letzten Kopiervorgang kann dadurch nicht mehr als `Completed` enden.
- Der Regressionstest `cancel_accepted_after_last_copy_wins_over_engine_completed_summary`
  erzwingt diese Reihenfolge mit synchronisierten Threads statt Timing- oder
  Sleep-Annahmen. Der erwartete Terminalstatus ist `Cancelled`.

### Journal und History-Recovery

- `JournalEventSink` behandelt Worker-Events zentral. Ein fehlgeschlagenes
  `FileStarted`-Append bricht den Import ab, bevor die Datei kopiert werden
  kann. Ein fehlgeschlagenes `FileFinished`-Append wird als Sessionfehler
  sichtbar; ein sauberer `Completed`-Status wird bei Persistenzfehlern
  verhindert.
- Beim Start vergleicht `reconcile_startup` die terminalen SQLite-History-
  Einträge mit dem Journal. Ein fehlendes `SessionFinished` wird ergänzt;
  ein abweichender terminaler Status wird mit
  `SessionStatusReconciled` nachvollziehbar korrigiert. Wiederholte
  Reconciliation ist idempotent und erhält noch offene Dateioperationen.
- Ein unvollständiges letztes Journal-Record wird beim Öffnen bis zur letzten
  vollständig abgeschlossenen Zeile repariert. Nach einem Append-Fehler wird
  der Writer vergiftet, sodass weitere Records nicht an einen möglicherweise
  partiellen Record angehängt werden.
- Die Tests decken unter anderem Idempotenz, Statuskorrektur, Erhalt offener
  Dateien, Abbruch nach der letzten Kopie sowie injizierte Fehler bei
  `FileStarted` und `FileFinished` ab.

### Dateiintegrität und Recovery-Grenzen

- Die Finalisierung verwendet kein Check-then-rename mehr. Native
  No-Replace-Rename oder atomare Hard-Link-Erstellung verhindern das
  Überschreiben vorhandener Ziele; wenn beides nicht unterstützt wird,
  schlägt die Operation geschlossen fehl.
- Verzeichnis-Sync-Fehler nach dem Rename werden weitergegeben statt als
  Erfolg verschluckt. Bei einem Fehler direkt nach dem Rename kann die
  Zieldatei physisch bereits vorhanden sein, während das Journal die Operation
  noch als offen führt. Recovery markiert sie deshalb nicht automatisch als
  erfolgreich; sie bleibt prüfbar und erfordert gegebenenfalls eine erneute
  Bewertung.
- Ein Prozessabbruch kann eine session-markierte temporäre `.part`-Datei
  hinterlassen. Recovery meldet nur eindeutig zuordenbare temporäre Dateien
  und löscht sie absichtlich nicht automatisch. So werden fremde Dateien
  nicht entfernt; eine Bereinigung muss bewusst manuell erfolgen.
- Ein Crash nach dem SQLite-Commit, aber vor `SessionFinished`, wird beim
  nächsten Start reconciled. Wenn Journaldatei oder Datenträger nicht
  verfügbar sind, kann die Reconciliation nicht erfolgreich sein; der Fehler
  wird sichtbar gemacht und nicht als erfolgreiche Recovery ausgegeben.
- Auf Plattformen ohne portable Verzeichnis-Sync-Unterstützung gibt es keine
  zusätzliche explizite Directory-Metadaten-Flush-Garantie. Die
  Plattform-Rename-Semantik bleibt maßgeblich.

## Prüfungen und Review

Lokale Prüfungen nach den Codeänderungen:

| Prüfung | Befehl | Ergebnis |
|---|---|---|
| Rust-Format | `cargo fmt --all -- --check` | bestanden |
| Rust-Lint | `cargo clippy --workspace --all-targets --all-features -- -D warnings` | bestanden |
| Rust-Tests | `cargo test --workspace --all-features` | 145 bestanden |
| Frontend-Lint | `npm run lint` | bestanden |
| Frontend-Build/Typen | `npm run build` | bestanden |
| Whitespace | `git diff --check` | bestanden |

Der unabhängige Code-Review für Patch 3 fand keine wesentlichen Probleme. Eine
zweite Prüfung nach dem anschließenden `JournalEventSink`-Refactoring und den
injizierten Journal-Schreibfehlertests fand ebenfalls keine wesentlichen
Probleme.

GitHub-CI-Lauf [48511879109](https://github.com/Leon83858/RAW_Importer/actions/runs/48511879109)
für Patch-3-Commit `54d51bbd457b5ad8439278b7f67b1be7b0a50ccc` ist vollständig
erfolgreich: Rust-Core auf Windows und macOS, Tauri-Workspace auf Ubuntu
sowie Frontend-Lint/Types/Build bestanden.

## Commits, Architektur und Grenzen

- `01b69b06e5b3565607c144f7236318121e44d1ff`: Journal-Replay und
  Copy-Event-Persistierung gehärtet. Der erste Windows-CI-Lauf scheiterte,
  weil ein Append-only-Handle nicht gekürzt werden konnte.
- `66e6ccc85a8f97d503fc40837640228e295e629d`: Torn-Tail-Reparatur mit
  separatem Read/Write-Handle; CI-Lauf `48509292847` bestanden.
- `b91a353f191531c23bf05aefd4dfc890df93e40b`: No-Replace-Finalisierung und
  Directory-Sync-Fehlerbehandlung; CI-Lauf `48509952838` bestanden.
- `54d51bbd457b5ad8439278b7f67b1be7b0a50ccc`: Abbruch-Race,
  History/Journal-Reconciliation und injizierte Journal-Fehlertests. Der
  Branch-Remote wurde auf exakt diesen SHA verifiziert; CI-Lauf `48511879109`
  bestand mit allen vier Jobs.

Es wurden keine Modulgrenzen oder neuen Architekturkomponenten eingeführt;
GitDiagram wurde deshalb nicht erneut geprüft. `main` blieb bei
`09e652b7655d070cf1c4a187b724782a35f5796b`. Es wurden weder Releases noch
Force-Pushes durchgeführt.

