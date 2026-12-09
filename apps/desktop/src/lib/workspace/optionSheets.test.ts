import { render } from "svelte/server";
import { expect, it } from "vitest";
import { DEFAULT_SETTINGS } from "../settings";
import AddPageMenu from "./AddPageMenu.svelte";
import Dialog from "./Dialog.svelte";
import ExportMenu from "./ExportMenu.svelte";
import SettingsPanel from "./SettingsPanel.svelte";
import AddonForm from "./addons/AddonForm.svelte";
import { INCLUDE_EVERYTHING } from "./exportTarget";
import * as focus from "./focus";

const noop = () => {};
const addPage = {
  where: "after" as const, orientation: "portrait" as const,
  groups: [{ id: "paper", title: "Paper", sources: [{ id: "plain", label: "Plain", onSelect: noop }] }],
  tones: [], toneId: "", sizes: [], sizeId: "", previewAspect: 1,
  geometry: { widthPt: 100, heightPt: 100 }, currentPageId: "page", pageNumber: 1, pageCount: 1,
  canPlaceRelative: true, onWhereChange: noop, onToneChange: noop, onSizeChange: noop,
  onOrientationChange: noop, onClose: noop,
};

it.each([false, true])("keeps the commit outside the hidden preview (editBackground=%s)", editBackground => {
  const { body } = render(AddPageMenu, { props: { ...addPage, editBackground } });
  expect(body).toMatch(/<\/dl>\s*<\/div>\s*<div class="commit[^"]*">\s*<button[^>]*class="add\b/);
});

it.each([
  ["Add page", () => render(AddPageMenu, { props: addPage }).body],
  ["Export", () => render(ExportMenu, { props: {
    choice: { scope: "notebook", pages: "", include: INCLUDE_EVERYTHING, splitCalculationsA4: false },
    pageNumber: 1, pageCount: 1, onChange: noop, onExport: noop, onClose: noop,
  } }).body],
  ["Settings", () => render(SettingsPanel, { props: {
    settings: DEFAULT_SETTINGS, actions: { openMetrics: noop, changePython: noop }, onChange: noop, onClose: noop,
  } }).body],
  ["Addon form", () => render(AddonForm, { props: {
    entries: [], root: "", pageId: "", flush: async () => true, commit: async () => true, onClose: noop,
  } }).body],
  ["Dialog", () => render(Dialog, { props: { title: "Dialog" } }).body],
] as const)("%s exposes a modal dialog", (_, body) => {
  expect(body()).toMatch(/<div[^>]*role="dialog"[^>]*aria-modal="true"/);
});

it("reserves Enter on buttons and selects for their native action", () => {
  for (const control of ["button", "select", null]) {
    const target = { closest: (selector: string) => control && selector.split(", ").includes(control) };
    const event = { key: "Enter", target, defaultPrevented: false } as unknown as KeyboardEvent;
    expect(focus.isSheetCommitKey(event)).toBe(control === null);
    expect(focus.isSheetCommitKey({ ...event, key: "Tab" })).toBe(false);
  }
});
