import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { ImportState } from "../../types/generated/ImportState";
import type { Progress } from "../../types/generated/Progress";
import type { SessionSnapshot } from "../../types/generated/SessionSnapshot";
import { catalogues } from "../../i18n/catalogues";
import { I18nProvider } from "../../i18n/context";
import { ProgressView } from "./ProgressView";

const t = catalogues.english;

const progress: Progress = {
  files_total: 1,
  files_done: 1,
  imported: 1,
  skipped: 0,
  failed: 0,
  bytes_total: 12,
  bytes_done: 12,
  current_file: null,
  elapsed_ms: 20,
  bytes_per_second: 600,
  eta_ms: 0,
};

function snapshot(state: ImportState, result: SessionSnapshot["result"] = null): SessionSnapshot {
  return { seq: 1, state, session_id: null, progress, result, error: null };
}

function renderProgressView(value: SessionSnapshot) {
  return render(
    <I18nProvider language="english">
      <ProgressView
        snapshot={value}
        onPause={vi.fn()}
        onResume={vi.fn()}
        onCancel={vi.fn()}
        onDone={vi.fn()}
      />
    </I18nProvider>,
  );
}

describe("ProgressView", () => {
  it("shows a full transfer bar while finalization is still running", () => {
    renderProgressView(snapshot("finalizing"));

    expect(screen.getByText(t.states.finalizing)).toBeInTheDocument();
    expect(screen.getByRole("progressbar", { name: t.progressAria })).toHaveAttribute("aria-valuenow", "100");
    expect(screen.queryByRole("button", { name: t.cancel })).not.toBeInTheDocument();
  });

  it("shows persistence failures as a completed-with-errors result", () => {
    const result: NonNullable<SessionSnapshot["result"]> = {
      session_id: "session-1",
      end: "completed_with_errors",
      progress,
      failures: [],
      history_error: null,
      journal_error: "disk unavailable",
    };

    renderProgressView(snapshot("completed_with_errors", result));

    const resultElement = screen.getByRole("status");
    expect(resultElement).toHaveTextContent(t.states.completed_with_errors);
    expect(resultElement).toHaveTextContent(t.journalError("disk unavailable"));
  });

  it("does not present a cancelled import as successful", () => {
    const result: NonNullable<SessionSnapshot["result"]> = {
      session_id: "session-2",
      end: "cancelled",
      progress,
      failures: [],
      history_error: null,
      journal_error: null,
    };

    renderProgressView(snapshot("cancelled", result));

    expect(screen.getByText(t.resultCancelled)).toBeInTheDocument();
    expect(screen.queryByText(t.resultDone)).not.toBeInTheDocument();
  });
});
