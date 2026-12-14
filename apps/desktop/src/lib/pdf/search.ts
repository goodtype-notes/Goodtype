import type { PDFDocumentProxy } from "pdfjs-dist";
import type { TextItem, TextStyle } from "pdfjs-dist/types/src/display/api";

import type { PdfBackgroundPage, PdfMatchBox, SearchHit } from "../settings";
import { pdfDocument } from "./document";
import { listPdfBackgroundPages } from "../ipc/notebook";

const CONTEXT = 40;
/** Enough to step through; a one-letter query would otherwise list a whole script. */
export const MAX_PDF_MATCHES = 500;

type PageText = {
  text: string;
  /** For each character of `text`: its item and offset in it, or null for a line break. */
  origins: ([number, number] | null)[];
  items: TextItem[];
  styles: Record<string, TextStyle>;
  viewport: { width: number; height: number; convertToViewportPoint(x: number, y: number): number[] };
};

/** Extracted page text, dropped together with the parsed document it came from. */
const texts = new WeakMap<PDFDocumentProxy, Map<number, Promise<PageText>>>();

export function pdfPageKey(root: string, sourcePath: string, page: number): string {
  return `${root}\0${sourcePath}\0${page}`;
}

/** The highlight key for recognized handwriting on a notebook page. */
export function inkPageKey(root: string, pageId: string): string {
  return `${root}\0ink\0${pageId}`;
}

/** Give a store hit on recognized handwriting the same highlight a PDF text match has. */
export function withInkHighlight(root: string, hit: SearchHit): SearchHit {
  if (hit.kind !== "handwriting" || !hit.boxes?.length) return hit;
  return { ...hit, pdf: { id: `${hit.pageId}:${hit.objectId}`, key: inkPageKey(root, hit.pageId), boxes: hit.boxes } };
}

async function extract(document: PDFDocumentProxy, number: number): Promise<PageText> {
  const page = await document.getPage(number);
  const content = await page.getTextContent();
  const items = content.items.filter((item): item is TextItem => "str" in item);
  let text = "";
  const origins: PageText["origins"] = [];
  const append = (character: string, origin: [number, number] | null) => {
    const space = /\s/.test(character);
    if (space && text.endsWith(" ")) return;
    text += space ? " " : character;
    origins.push(origin);
  };
  items.forEach((item, index) => {
    for (let offset = 0; offset < item.str.length; offset += 1) append(item.str[offset], [index, offset]);
    if (item.hasEOL) append(" ", null);
  });
  return { text, origins, items, styles: content.styles, viewport: page.getViewport({ scale: 1 }) };
}

function pageText(document: PDFDocumentProxy, number: number): Promise<PageText> {
  let pages = texts.get(document);
  if (!pages) texts.set(document, (pages = new Map()));
  let text = pages.get(number);
  if (!text) {
    text = extract(document, number);
    pages.set(number, text);
    text.catch(() => pages.delete(number));
  }
  return text;
}

let measure: OffscreenCanvasRenderingContext2D | null | undefined;

/**
 * How far into a text run a character offset lies. pdf.js reports the width of a whole run only, so
 * the position inside it is measured with the closest generic font and scaled to that width.
 */
function fraction(text: string, offset: number, family: string): number {
  if (measure === undefined)
    measure = typeof OffscreenCanvas === "undefined" ? null : new OffscreenCanvas(1, 1).getContext("2d");
  if (measure) {
    measure.font = `100px ${family}`;
    const whole = measure.measureText(text).width;
    if (whole > 0) return measure.measureText(text.slice(0, offset)).width / whole;
  }
  return offset / text.length;
}

/** The area a match covers, one box per text run, as fractions of the page as it is displayed. */
function matchBoxes({ origins, items, styles, viewport }: PageText, start: number, end: number): PdfMatchBox[] {
  const runs = new Map<number, [number, number]>();
  for (const origin of origins.slice(start, end)) {
    if (!origin) continue;
    const [index, offset] = origin;
    const run = runs.get(index);
    if (run) run[1] = offset + 1;
    else runs.set(index, [offset, offset + 1]);
  }
  return [...runs].map(([index, [from, to]]) => {
    const item = items[index];
    const [a, b, c, d, e, f] = item.transform;
    const along = Math.hypot(a, b) || 1;
    const size = Math.hypot(c, d) || 1;
    const style = styles[item.fontName];
    const family = style?.fontFamily || "sans-serif";
    const xs = [from, to].map((offset) => item.width * fraction(item.str, offset, family));
    const ys = [(style?.descent || -0.2) * size, (style?.ascent || 0.8) * size];
    const corners = xs.flatMap((x) =>
      ys.map((y) =>
        viewport.convertToViewportPoint(
          e + (a / along) * x + (c / size) * y,
          f + (b / along) * x + (d / size) * y,
        ),
      ),
    );
    const horizontal = corners.map(([x]) => x / viewport.width);
    const vertical = corners.map(([, y]) => y / viewport.height);
    const x = Math.min(...horizontal);
    const y = Math.min(...vertical);
    return { x, y, width: Math.max(...horizontal) - x, height: Math.max(...vertical) - y };
  });
}

/**
 * The one PDF text search: the search box and the assistant's `search` both call it. Lists the
 * notebook's PDF-backed pages, then searches them; `onStart` reports whether any exist.
 */
export async function searchPdfText(
  root: string,
  query: string,
  current: () => boolean,
  onHits: (hits: SearchHit[]) => void,
  onStart?: (hasPdf: boolean) => void,
): Promise<{ unreadable: number; truncated: boolean }> {
  const pages = await listPdfBackgroundPages(root);
  if (!current()) return { unreadable: 0, truncated: false };
  onStart?.(pages.length > 0);
  return searchPdfBackgrounds(root, pages, query, current, onHits);
}

/**
 * Case-insensitive search of the text layer behind each PDF-backed page, one hit per occurrence.
 * Scanned pages have no text layer and never match. Hits arrive page by page so a long PDF fills
 * the list while it is still being read; `current` stops a superseded search.
 */
export async function searchPdfBackgrounds(
  root: string,
  pages: PdfBackgroundPage[],
  query: string,
  current: () => boolean,
  onHits: (hits: SearchHit[]) => void,
): Promise<{ unreadable: number; truncated: boolean }> {
  const literal = query.trim().replace(/\s+/g, " ").replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const pattern = new RegExp(literal, "giu");
  let unreadable = 0;
  let found = 0;
  for (const { pageId, pageNumber, sourcePath, page } of pages) {
    if (!current()) break;
    try {
      const content = await pageText(await pdfDocument(root, sourcePath), page);
      const matches = [...content.text.matchAll(pattern)];
      if (matches.length === 0 || !current()) continue;
      const key = pdfPageKey(root, sourcePath, page);
      const hits = matches.slice(0, MAX_PDF_MATCHES - found).map((match, occurrence): SearchHit => {
        const end = match.index + match[0].length;
        return {
          pageId,
          pageNumber,
          objectId: "pdf-background",
          excerpt: content.text.slice(Math.max(0, match.index - CONTEXT), end + CONTEXT).trim(),
          pdf: { id: `${pageId}:${occurrence}`, key, boxes: matchBoxes(content, match.index, end) },
        };
      });
      found += hits.length;
      onHits(hits);
      if (hits.length < matches.length) return { unreadable, truncated: true };
    } catch {
      unreadable += 1;
    }
  }
  return { unreadable, truncated: false };
}
