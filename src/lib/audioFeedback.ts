export type ImportFeedbackOutcome =
  | "completed"
  | "completed_with_errors"
  | "cancelled"
  | "failed";

type AudioFeedback = {
  activate: () => Promise<void>;
  play: (outcome: ImportFeedbackOutcome) => Promise<void>;
};

const FREQUENCIES: Record<ImportFeedbackOutcome, number> = {
  completed: 880,
  completed_with_errors: 392,
  cancelled: 523,
  failed: 220,
};
const MAX_VOLUME = 0.06;
const DURATION_SECONDS = 0.18;

export function createAudioFeedback(
  createContext: () => AudioContext,
  reportError: (error: unknown) => void,
): AudioFeedback {
  let context: AudioContext | null = null;
  const getContext = () => (context ??= createContext());

  async function activate() {
    try {
      const current = getContext();
      if (current.state === "suspended") await current.resume();
    } catch (error) {
      reportError(error);
    }
  }

  async function play(outcome: ImportFeedbackOutcome) {
    try {
      const current = getContext();
      if (current.state === "suspended") await current.resume();

      const oscillator = current.createOscillator();
      const gain = current.createGain();
      const start = current.currentTime;
      oscillator.type = "sine";
      oscillator.frequency.setValueAtTime(FREQUENCIES[outcome], start);
      gain.gain.setValueAtTime(MAX_VOLUME, start);
      gain.gain.exponentialRampToValueAtTime(0.001, start + DURATION_SECONDS);
      oscillator.connect(gain);
      gain.connect(current.destination);
      oscillator.addEventListener(
        "ended",
        () => {
          oscillator.disconnect();
          gain.disconnect();
        },
        { once: true },
      );
      oscillator.start(start);
      oscillator.stop(start + DURATION_SECONDS);
    } catch (error) {
      reportError(error);
    }
  }

  return { activate, play };
}

export function claimSessionFeedback(
  handled: Set<string>,
  sessionId: string,
  outcome: ImportFeedbackOutcome,
): boolean {
  const key = `${sessionId}:${outcome}`;
  if (handled.has(key)) return false;
  handled.add(key);
  return true;
}

export function notifySessionFeedback(
  handled: Set<string>,
  activeSessionId: string | null,
  sessionId: string,
  outcome: ImportFeedbackOutcome,
  enabled: boolean,
  play: (outcome: ImportFeedbackOutcome) => void,
): void {
  if (activeSessionId !== sessionId || !claimSessionFeedback(handled, sessionId, outcome)) return;
  if (enabled) play(outcome);
}

const audioFeedback = createAudioFeedback(
  () => new AudioContext(),
  (error) => console.warn("Import audio feedback failed:", error),
);

export const activateAudioFeedback = audioFeedback.activate;
export const playImportFeedback = audioFeedback.play;
