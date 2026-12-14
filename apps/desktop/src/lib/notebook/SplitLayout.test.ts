import { createRawSnippet } from "svelte";
import { render } from "svelte/server";
import { describe, expect, it, vi } from "vitest";
import SplitLayout from "./SplitLayout.svelte";
import source from "./SplitLayout.svelte?raw";
import {
  activatesOnPointer, clampLead, defaultShare, keyLead, resolveOrientation, toggleOrientation,
} from "./splitLayout";

const snippet = (html: string) => createRawSnippet(() => ({ render: () => html }));
const props = (split: boolean) => ({
  primary: snippet("<p>primary-view</p>"),
  secondary: snippet("<p>secondary-view</p>"),
  split, pdf: false, active: 0 as const, titles: ["Notes · 3", "Notes · 7"] as [string, string],
  onClose: vi.fn(), onChoose: vi.fn(), onActivate: vi.fn(),
});

describe("split layout markup", () => {
  it("renders only the primary view, without chrome, when not split", () => {
    const { body } = render(SplitLayout, { props: props(false) });
    expect(body).toContain("primary-view");
    expect(body).not.toContain("secondary-view");
    expect(body).not.toContain("pane-header");
    expect(body).not.toContain('role="separator"');
  });

  it("adds two headers, one divider and the second view when split", () => {
    const { body } = render(SplitLayout, { props: props(true) });
    expect(body).toContain("primary-view");
    expect(body).toContain("secondary-view");
    expect(body.match(/class="pane-header/g)).toHaveLength(2);
    expect(body.match(/role="separator"/g)).toHaveLength(1);
    expect(body).toContain("Notes · 3");
    expect(body).toContain("Notes · 7");
    // Only the active view carries the focus marker.
    expect(body.match(/class="pane[^"]*\bactive\b/g)).toHaveLength(1);
  });

  it.each([0, 1] as const)("limits the library to pane %i and keeps both canvases mounted", (choosing) => {
    const { body } = render(SplitLayout, {
      props: { ...props(true), choosing, picker: snippet("<p>library-picker</p>") },
    });
    expect(body.match(/library-picker/g)).toHaveLength(1);
    expect(body).toContain("primary-view");
    expect(body).toContain("secondary-view");
    const panes = body.split('<section').slice(1);
    expect(panes[choosing]).toContain("library-picker");
    expect(panes[choosing]).toContain("inert");
    expect(panes[1 - choosing]).not.toContain("inert");
    expect(body).not.toContain("<dialog");
  });

  // No DOM test runner is installed, so guard remounting structurally: the primary snippet is
  // rendered exactly once and outside every {#if}, {#each}, {#key} and {#await} block.
  it("renders the primary view once, outside any block that could remount it", () => {
    const markup = source.slice(source.indexOf("</script>"));
    const uses = markup.split("{@render primary()}");
    expect(uses).toHaveLength(2);
    const before = uses[0].replace(/{#snippet[\s\S]*?{\/snippet}/g, "");
    const opened = (before.match(/{#(if|each|key|await)\b/g) ?? []).length;
    const closed = (before.match(/{\/(if|each|key|await)}/g) ?? []).length;
    expect(opened).toBe(closed);
  });
});

describe("split layout geometry", () => {
  it("starts equal for two notebook views and gives a PDF 40%", () => {
    expect(defaultShare(false)).toBe(0.5);
    expect(defaultShare(true)).toBe(0.6);
  });

  it("keeps both panes at least the minimum width", () => {
    expect(clampLead(0.05, 1000)).toBe(0.16);
    expect(clampLead(0.99, 1000)).toBe(0.84);
    expect(clampLead(0.4, 1000)).toBe(0.4);
    expect(clampLead(0.1, 200)).toBe(0.5);
    expect(clampLead(0.3, 0)).toBe(0.5);
    expect(clampLead(Number.NaN, 1000)).toBe(0.5);
  });

  it("follows the window shape until the user overrides it, and toggles back to auto", () => {
    expect(resolveOrientation(null, 1200, 800)).toBe("row");
    expect(resolveOrientation(null, 800, 1200)).toBe("column");
    expect(resolveOrientation("column", 1200, 800)).toBe("column");
    const forced = toggleOrientation(null, 1200, 800);
    expect(forced).toBe("column");
    expect(toggleOrientation(forced, 1200, 800)).toBeNull();
  });

  it("maps divider keys to steps, limits and reset", () => {
    expect(keyLead("ArrowLeft", 0.5)).toBeCloseTo(0.45);
    expect(keyLead("ArrowDown", 0.5)).toBeCloseTo(0.55);
    expect(keyLead("Home", 0.5)).toBe(0);
    expect(keyLead("End", 0.5)).toBe(1);
    expect(keyLead("Enter", 0.5)).toBeNull();
    expect(keyLead("a", 0.5)).toBeUndefined();
  });

  it("activates on pen and mouse, never on touch scrolling or the read-only PDF", () => {
    expect(activatesOnPointer("pen", 1, false)).toBe(true);
    expect(activatesOnPointer("mouse", 0, true)).toBe(true);
    expect(activatesOnPointer("touch", 1, false)).toBe(false);
    expect(activatesOnPointer("pen", 1, true)).toBe(false);
  });
});
