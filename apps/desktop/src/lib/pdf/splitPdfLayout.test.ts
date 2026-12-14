import { describe, expect, it } from "vitest";
import { anchorAt, clampPageNumber, clampScroll, fitWidthZoom, layoutPdf, nearbyPages, pageIndexAt, scrollFor, PDF_PAD } from "./splitPdfLayout";

const a4 = { widthPt: 600, heightPt: 800 };
const pages = [a4, { widthPt: 300, heightPt: 200 }, a4, a4, a4];

describe("split PDF layout", () => {
  it("fits the widest page and centres narrower ones", () => {
    const zoom = fitWidthZoom(pages, 300 + 2 * PDF_PAD);
    const layout = layoutPdf(pages, zoom, 324);
    expect(zoom).toBe(0.5);
    expect(layout.width).toBe(324);
    expect(layout.pages[0].left).toBe(PDF_PAD);
    expect(layout.pages[1].left).toBe(87);
    expect(layout.pages[1].top).toBe(PDF_PAD + 400 + PDF_PAD);
  });

  it("keeps only pages within a screen of the window", () => {
    const layout = layoutPdf(pages, 1, 800);
    expect(nearbyPages(layout, 0, 400)).toEqual([0, 0]);
    expect(nearbyPages(layout, layout.pages[3].top, 400)).toEqual([2, 3]);
    expect(pageIndexAt(layout, 1e9)).toBe(4);
  });

  it("holds the anchored page point through zoom and pane resize", () => {
    const viewport = { x: 200, y: 100 };
    const before = layoutPdf(pages, 1, 500);
    const anchor = anchorAt(before, viewport, { x: 40, y: 1100 });
    const after = layoutPdf(pages, 2, 700);
    const restored = anchorAt(after, viewport, scrollFor(after, anchor, viewport));
    expect(restored.index).toBe(anchor.index);
    expect(restored.point.x).toBeCloseTo(anchor.point.x);
    expect(restored.point.y).toBeCloseTo(anchor.point.y);
  });

  it("clamps scroll and page numbers", () => {
    const layout = layoutPdf([a4], 1, 800);
    expect(clampScroll({ x: 50, y: 5000 }, layout, { width: 800, height: 400 })).toEqual({ x: 0, y: layout.height - 400 });
    expect(clampPageNumber(9, 5)).toBe(5);
    expect(clampPageNumber(Number.NaN, 5)).toBe(1);
  });
});
