import { afterEach, expect, it } from "vitest";
import { createRawSnippet } from "svelte";
import { render } from "svelte/server";
import { setLanguage, translate } from "../i18n";
import { typstSnippets } from "../editor/snippets";
import LassoPanel from "./LassoPanel.svelte";
import PaletteEditor from "./PaletteEditor.svelte";
import PalettePocket from "./PalettePocket.svelte";
import ShapeCard from "./ShapeCard.svelte";
import ToolCard from "./ToolCard.svelte";
import WidthPanel from "./WidthPanel.svelte";
import { DEFAULT_LASSO_TARGETS } from "./lasso";

afterEach(() => setLanguage("en"));
const noop = () => {};
const dock = "left" as const;
const captions = (body: string) => Array.from(
  body.matchAll(/<span class="name [^"]+">([^<]+)<\/span>/g), match => match[1],
);

it.each([
  ["en", "Width", "Spacing", "Solid"],
  ["de", "Breite", "Abstand", "Durchgezogen"],
] as const)("renders width captions and pattern labels in %s", (language, width, spacing, solid) => {
  setLanguage(language);
  const body = render(WidthPanel, { props: {
    widthPt: 2, pattern: "dashed", onPatternChange: noop, onSpacingChange: noop, onCommit: noop, onClose: noop,
  } }).body;
  expect(captions(body)).toEqual([width, spacing]);
  expect(body).toContain(`title="${solid}"`);
});

it.each([
  ["en", "Maximum taper", "Opacity"],
  ["de", "Maximale Verjüngung", "Deckkraft"],
] as const)("renders tool captions in %s", (language, taper, opacity) => {
  setLanguage(language);
  const pen = render(ToolCard, { props: { dock, label: "Pen", tool: "pen", onClose: noop,
    preset: { type: "fountain", color: "#000000", pressure: true, widthPt: 2, pattern: "solid" } } }).body;
  const highlighter = render(ToolCard, { props: { dock, label: "Highlighter", tool: "highlighter", onClose: noop,
    preset: { type: "marker", color: "#ffff00", pressure: false, widthPt: 2, pattern: "solid" } } }).body;
  expect(captions(pen)).toContain(taper);
  expect(captions(highlighter)).toContain(opacity);
});

it.each([
  ["en", "Spacing", "Held line minimum"],
  ["de", "Abstand", "Mindestlänge gehaltener Linien"],
] as const)("renders shape captions in %s", (language, spacing, minimum) => {
  setLanguage(language);
  const body = render(ShapeCard, { props: {
    dock, kind: "line", pattern: "dashed", spacing: 1, fill: false, constrain: false, endSnap: false,
    drawAndHold: true, strokeColor: "#000000", strokeWidthPt: 2,
    onKindChange: noop, onFillChange: noop, onConstrainChange: noop, onEndSnapChange: noop,
    onDrawAndHoldChange: noop, onEndCapChange: noop, onPatternChange: noop, onSpacingChange: noop, onClose: noop,
  } }).body;
  expect(captions(body)).toEqual([language === "en" ? "Shapes" : "Formen", spacing, minimum]);
});

it("preserves German noun capitalisation in the palette controls", () => {
  setLanguage("de");
  const lasso = render(LassoPanel, { props: { targets: DEFAULT_LASSO_TARGETS, onChange: noop } }).body;
  const editor = render(PaletteEditor, { props: {
    title: translate("workspace.lasso"), dock, anchor: {} as HTMLElement, onClose: noop, onDismiss: noop,
    children: createRawSnippet(() => ({ render: () => "<span></span>" })),
  } }).body;
  const pocket = render(PalettePocket, { props: {
    kind: "ink", forSelection: true,
  } }).body;
  const slider = render(WidthPanel, { props: { widthPt: 2, onCommit: noop, onClose: noop } }).body;
  expect(lasso).toContain('aria-label="Handschrift auswählen"');
  expect(editor).toContain('aria-label="Lasso schließen"');
  expect(pocket).toContain('aria-label="Stil für die Auswahl"');
  expect(pocket).toContain('title="Änderungen gelten für die Auswahl"');
  expect(slider).toContain('aria-label="Strichbreite verringern"');
  expect(slider).toContain('aria-label="Strichbreite erhöhen"');
});

it("localizes both snippet descriptions while preserving Typst labels", () => {
  setLanguage("de");
  expect(typstSnippets().filter(({ label }) => label === "frac" || label === "lim"))
    .toMatchObject([{ label: "frac", detail: "Bruch" }, { label: "lim", detail: "Grenzwert" }]);
});
