import type { PdfBackgroundPage } from "../settings";
export type { SplitSide as Side } from "./splitLayout";
export type SplitTarget =
  | { kind: "page"; root: string; id: string }
  | { kind: "book"; root: string }
  | { kind: "pdf"; root: string; sourcePath: string; initialPage: number };

export function pdfChoices(pages: PdfBackgroundPage[], current: string) {
  const files = new Map<string, number>();
  for (const { pageId, sourcePath, page } of pages) {
    if (!files.has(sourcePath) || pageId === current) files.set(sourcePath, page);
  }
  return files;
}

/** Only the existing library command can re-admit a recent root. */
export function relativeNotebook(library: string, root: string) {
  const prefix = library.replaceAll("\\", "/").replace(/\/+$/, "") + "/";
  const path = root.replaceAll("\\", "/");
  if (!path.startsWith(prefix)) return null;
  const relative = path.slice(prefix.length);
  return relative.split("/").some(part => !part || part === "." || part === "..") ? null : relative;
}
