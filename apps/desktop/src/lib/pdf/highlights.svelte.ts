import type { PdfMatch } from "../settings";

/** What the open search is showing on PDF pages. Session state only: never saved or exported. */
export const searchHighlights = $state<{ matches: PdfMatch[]; activeId: string }>({
  matches: [],
  activeId: "",
});
