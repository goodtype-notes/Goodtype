import { expect, it, vi } from "vitest";

import type { SearchHit } from "../settings";
import { MAX_PDF_MATCHES, searchPdfBackgrounds } from "./search";

const { getTextContent, pdfDocument } = vi.hoisted(() => {
  const run = (str: string, y: number, hasEOL = false) =>
    ({ str, hasEOL, width: str.length * 10, fontName: "f", transform: [10, 0, 0, 10, 100, y] });
  const getTextContent = vi.fn(async (number: number) => ({
    styles: { f: { ascent: 0.8, descent: -0.2, fontFamily: "serif" } },
    items:
      number === 1
        ? [run("Conservation of", 900, true), run("Momentum (p), momentum", 880)]
        : [run("e".repeat(600), 900)],
  }));
  // A 1000 x 1000 page, with PDF's origin at the bottom left.
  const viewport = { width: 1000, height: 1000, convertToViewportPoint: (x: number, y: number) => [x, 1000 - y] };
  const document = {
    getPage: async (number: number) => ({
      getTextContent: () => getTextContent(number),
      getViewport: () => viewport,
    }),
  };
  const pdfDocument = vi.fn(async (_root: string, path: string) => {
    if (path === "broken.pdf") throw new Error("unreadable");
    return document;
  });
  return { getTextContent, pdfDocument };
});
vi.mock("./document", () => ({ pdfDocument }));

const pages = [
  { pageId: "a", pageNumber: 1, sourcePath: "script.pdf", page: 1 },
  { pageId: "c", pageNumber: 2, sourcePath: "broken.pdf", page: 1 },
  { pageId: "b", pageNumber: 3, sourcePath: "script.pdf", page: 2 },
];

async function search(query: string) {
  const hits: SearchHit[] = [];
  const result = await searchPdfBackgrounds("root", pages, query, () => true, (found) => hits.push(...found));
  return { hits, ...result };
}

const rounded = (hit: SearchHit) =>
  hit.pdf!.boxes.map((box) => [box.x, box.y, box.width, box.height].map((value) => Number(value.toFixed(3))));

it("lists every occurrence with its place on the page, reading each page once", async () => {
  const { hits, unreadable, truncated } = await search("MOMENTUM");
  expect(hits.map((hit) => hit.pdf!.id)).toEqual(["a:0", "a:1"]);
  // Baseline 880 from the bottom, 10 high, starting 100 from the left, 10 per character.
  expect(rounded(hits[0])).toEqual([[0.1, 0.112, 0.08, 0.01]]);
  expect(rounded(hits[1])).toEqual([[0.24, 0.112, 0.08, 0.01]]);
  expect([unreadable, truncated]).toEqual([1, false]);
  await search("momentum");
  expect(getTextContent).toHaveBeenCalledTimes(2);
});

it("matches literally across a line break with one box per line", async () => {
  const { hits } = await search("of  momentum (p");
  expect(hits.map((hit) => hit.excerpt)).toEqual(["Conservation of Momentum (p), momentum"]);
  expect(rounded(hits[0])).toHaveLength(2);
});

it("caps a very common match and says so", async () => {
  const { hits, truncated } = await search("e");
  expect(hits).toHaveLength(MAX_PDF_MATCHES);
  expect(truncated).toBe(true);
});

it("stops once the search is superseded", async () => {
  pdfDocument.mockClear();
  await searchPdfBackgrounds("root", pages, "entropy", () => false, () => {});
  expect(pdfDocument).not.toHaveBeenCalled();
});
