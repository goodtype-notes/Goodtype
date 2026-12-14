import { clampZoom, pageToViewport, viewportToPage, type Point, type Size } from "../geometry/coordinates";
import type { PageGeometry } from "../model";

/** Screen pixels around and between pages; they do not scale with zoom. */
export const PDF_PAD = 12;

export type PdfLayout = {
  zoom: number;
  width: number;
  height: number;
  pages: { left: number; top: number; width: number; height: number }[];
};

export function fitWidthZoom(geometries: PageGeometry[], clientWidth: number): number {
  const widest = geometries.reduce((width, page) => Math.max(width, page.widthPt), 1);
  return clampZoom(Math.max(clientWidth - 2 * PDF_PAD, 1) / widest);
}

/** Pages stacked in one column, each centred, in scroll-content pixels. */
export function layoutPdf(geometries: PageGeometry[], zoom: number, clientWidth: number): PdfLayout {
  const width = geometries.reduce((max, page) => Math.max(max, page.widthPt * zoom + 2 * PDF_PAD), clientWidth);
  let top = PDF_PAD;
  const pages = geometries.map(page => {
    const box = { left: (width - page.widthPt * zoom) / 2, top, width: page.widthPt * zoom, height: page.heightPt * zoom };
    top += box.height + PDF_PAD;
    return box;
  });
  return { zoom, width, height: top, pages };
}

/** Indices of the first and last page within one screen of the visible window. */
export function nearbyPages(layout: PdfLayout, scrollTop: number, clientHeight: number): [number, number] {
  return [pageIndexAt(layout, scrollTop - clientHeight), pageIndexAt(layout, scrollTop + 2 * clientHeight)];
}

/** The page holding this content height; the gap under a page belongs to it. */
export function pageIndexAt(layout: PdfLayout, y: number): number {
  const next = layout.pages.findIndex(page => y < page.top + page.height + PDF_PAD);
  return next < 0 ? Math.max(layout.pages.length - 1, 0) : next;
}

export type PdfAnchor = { index: number; point: Point };

/** The page point under a viewport point, kept across a change of zoom or pane size. */
export function anchorAt(layout: PdfLayout, viewport: Point, scroll: Point): PdfAnchor {
  const index = pageIndexAt(layout, scroll.y + viewport.y);
  const page = layout.pages[index];
  return { index, point: viewportToPage(viewport, { pageOriginX: page.left - scroll.x, pageOriginY: page.top - scroll.y, zoom: layout.zoom }) };
}

/** The scroll position that puts the anchored page point back under the viewport point. */
export function scrollFor(layout: PdfLayout, anchor: PdfAnchor, viewport: Point): Point {
  const page = layout.pages[anchor.index];
  const at = pageToViewport(anchor.point, { pageOriginX: page.left, pageOriginY: page.top, zoom: layout.zoom });
  return { x: at.x - viewport.x, y: at.y - viewport.y };
}

export function clampScroll(scroll: Point, layout: PdfLayout, client: Size): Point {
  return {
    x: Math.min(Math.max(scroll.x, 0), Math.max(layout.width - client.width, 0)),
    y: Math.min(Math.max(scroll.y, 0), Math.max(layout.height - client.height, 0)),
  };
}

export function clampPageNumber(page: number, count: number): number {
  return Number.isFinite(page) ? Math.min(Math.max(Math.round(page), 1), Math.max(count, 1)) : 1;
}
