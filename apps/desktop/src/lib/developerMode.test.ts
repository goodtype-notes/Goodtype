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

it("keeps debug forcing separate from the stored switch", async () => {
  vi.stubGlobal("window", new EventTarget());
  const forced = { ...DEFAULT_SETTINGS, developerModeForced: true };
  load.mockResolvedValue(forced);
  expect((await loadSettings(true)).developerMode).toBe(false);
  expect(get(developerMode)).toBe(true);
  save.mockResolvedValue(forced);
  expect((await saveSettings(true, forced)).developerMode).toBe(false);
  expect(get(developerMode)).toBe(true);
  vi.unstubAllGlobals();
});

it("refreshes frontend addon availability only when the effective mode changes", async () => {
  const target = new EventTarget();
  const changed = vi.fn();
  target.addEventListener("goodtype:addon-availability-changed", changed);
  vi.stubGlobal("window", target);
  developerMode.set(false);
  save.mockResolvedValue(DEFAULT_SETTINGS);
  await saveSettings(true, DEFAULT_SETTINGS);
  expect(changed).not.toHaveBeenCalled();
  save.mockResolvedValue({ ...DEFAULT_SETTINGS, developerMode: true });
  await saveSettings(true, DEFAULT_SETTINGS);
  expect(changed).toHaveBeenCalledTimes(1);
  vi.unstubAllGlobals();
});
