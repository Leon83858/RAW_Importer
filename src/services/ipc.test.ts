import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";
import type { Settings } from "../types/generated/Settings";
import { ipc } from "./ipc";

const settings: Settings = {
  version: 3,
  paths: { source: null, destination: null },
  formats: { enabled: ["arw"], manual: [], include_all: false },
  conflict: "skip",
  structure: {
    layout: "year_month_day",
    month_naming: "english_compat",
    preserve_subfolders: true,
    type_folders: false,
  },
  parallelism: { mode: "sequential" },
  date_policy: ["filesystem_modified"],
  duplicates: {
    content_detection_enabled: false,
    scopes: ["destination_directory"],
    use_hash_cache: true,
    force_rehash: false,
  },
  updates: { check_on_start: false, prompted_for_version: null },
  ui: { language: "english", theme: "system", reduce_motion: false, sound_feedback: false },
};

afterEach(() => {
  clearMocks();
});

describe("Tauri IPC wrapper", () => {
  it("sends scan inputs to the native scan command", async () => {
    const calls: Array<{ command: string; args?: unknown }> = [];
    const preview = { files: [] };
    mockIPC((command, args) => {
      calls.push({ command, args });
      if (command === "scan") return preview;
      return undefined;
    });

    const result = await ipc.scan("/fixture/source", "/fixture/destination", settings);

    expect(result).toEqual(preview);
    expect(calls).toEqual([
      {
        command: "scan",
        args: { source: "/fixture/source", destination: "/fixture/destination", settings },
      },
    ]);
  });
});
