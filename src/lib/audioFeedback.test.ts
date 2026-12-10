import { describe, expect, it, vi } from "vitest";
import {
  createAudioFeedback,
  notifySessionFeedback,
  type ImportFeedbackOutcome,
} from "./audioFeedback";

function fakeContext() {
  const oscillator = {
    type: "sine" as OscillatorType,
    frequency: { setValueAtTime: vi.fn() },
    connect: vi.fn(),
    addEventListener: vi.fn(),
    disconnect: vi.fn(),
    start: vi.fn(),
    stop: vi.fn(),
  };
  const gain = {
    gain: {
      setValueAtTime: vi.fn(),
      exponentialRampToValueAtTime: vi.fn(),
    },
    connect: vi.fn(),
    disconnect: vi.fn(),
  };
  const context = {
    state: "running",
    currentTime: 12,
    destination: {},
    resume: vi.fn().mockResolvedValue(undefined),
    createOscillator: vi.fn(() => oscillator),
    createGain: vi.fn(() => gain),
  } as unknown as AudioContext;

  return { context, oscillator, gain };
}

describe("import audio feedback", () => {
  it("uses a short capped tone for each terminal outcome", async () => {
    const { context, oscillator, gain } = fakeContext();
    const feedback = createAudioFeedback(() => context, vi.fn());
    const frequencies: Record<ImportFeedbackOutcome, number> = {
      completed: 880,
      completed_with_errors: 392,
      cancelled: 523,
      failed: 220,
    };

    for (const [outcome, frequency] of Object.entries(frequencies) as [
      ImportFeedbackOutcome,
      number,
    ][]) {
      await feedback.play(outcome);
      expect(oscillator.frequency.setValueAtTime).toHaveBeenLastCalledWith(frequency, 12);
      expect(gain.gain.setValueAtTime).toHaveBeenLastCalledWith(0.06, 12);
      expect(gain.gain.exponentialRampToValueAtTime).toHaveBeenLastCalledWith(0.001, 12.18);
      expect(oscillator.start).toHaveBeenLastCalledWith(12);
      expect(oscillator.stop).toHaveBeenLastCalledWith(12.18);
    }
  });

  it("isolates audio failures from import completion", async () => {
    const failure = new Error("audio unavailable");
    const reportError = vi.fn();
    const feedback = createAudioFeedback(() => {
      throw failure;
    }, reportError);

    await expect(feedback.activate()).resolves.toBeUndefined();
    await expect(feedback.play("completed")).resolves.toBeUndefined();
    expect(reportError).toHaveBeenCalledTimes(2);
    expect(reportError).toHaveBeenCalledWith(failure);
  });

  it("claims a session and terminal outcome only once", () => {
    const handled = new Set<string>();
    const play = vi.fn();

    notifySessionFeedback(handled, null, "session-1", "completed", true, play);
    notifySessionFeedback(handled, "session-1", "session-1", "completed", true, play);
    notifySessionFeedback(handled, "session-1", "session-1", "completed", true, play);
    notifySessionFeedback(handled, "session-1", "session-1", "cancelled", true, play);
    notifySessionFeedback(handled, "session-2", "session-2", "completed", true, play);
    notifySessionFeedback(handled, "session-3", "session-3", "failed", true, play);

    expect(play).toHaveBeenCalledTimes(4);
    expect(play).toHaveBeenNthCalledWith(1, "completed");
    expect(play).toHaveBeenNthCalledWith(2, "cancelled");
    expect(play).toHaveBeenNthCalledWith(3, "completed");
    expect(play).toHaveBeenNthCalledWith(4, "failed");
  });

  it("does not play when opted out and does not replay if enabled later", () => {
    const handled = new Set<string>();
    const play = vi.fn();

    notifySessionFeedback(handled, "session-1", "session-1", "completed", false, play);
    notifySessionFeedback(handled, "session-1", "session-1", "completed", true, play);

    expect(play).not.toHaveBeenCalled();
  });
});
