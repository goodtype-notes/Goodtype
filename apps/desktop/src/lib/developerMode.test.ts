import { expect, it, vi } from "vitest";
import { get } from "svelte/store";
const { load, save } = vi.hoisted(() => ({ load: vi.fn(), save: vi.fn() }));
vi.mock("./ipc/workspace", () => ({ loadAppSettings: load, saveAppSettings: save }));
import { DEFAULT_SETTINGS, developerMode, loadSettings, saveSettings } from "./settings";

it("uses Rust's effective mode and does not publish a rejected save", async () => {
  vi.stubGlobal("window", new EventTarget());
  load.mockResolvedValue({ ...DEFAULT_SETTINGS, developerMode: true });
  await loadSettings(true);
  expect(get(developerMode)).toBe(true);
  save.mockRejectedValueOnce(new Error("disk full"));
  await expect(saveSettings(true, DEFAULT_SETTINGS)).rejects.toThrow("disk full");
  expect(get(developerMode)).toBe(true);
  save.mockResolvedValue(DEFAULT_SETTINGS);
  await saveSettings(true, DEFAULT_SETTINGS);
  expect(get(developerMode)).toBe(false);
  vi.unstubAllGlobals();
});
