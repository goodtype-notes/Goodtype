export type SplitSide = 0 | 1;
export type SplitOrientation = "row" | "column";

/** Smallest pane edge, in CSS pixels, the divider may leave on either side. */
export const MIN_PANE_PX = 160;
const KEY_STEP = 0.05;

/** The primary pane's share: equal for two editable views, 60/40 when the second is a PDF. */
export function defaultShare(pdf: boolean): number {
  return pdf ? 0.6 : 0.5;
}

/** Keeps the leading pane's share inside the room that leaves both panes `minPx` wide. */
export function clampLead(lead: number, sizePx: number, minPx = MIN_PANE_PX): number {
  const margin = sizePx > 0 ? Math.min(0.5, minPx / sizePx) : 0.5;
  if (!Number.isFinite(lead)) return 0.5;
  return Math.min(1 - margin, Math.max(margin, lead));
}

/** Left/right in landscape, top/bottom in portrait, unless the user chose one. */
export function resolveOrientation(override: SplitOrientation | null, width: number, height: number): SplitOrientation {
  return override ?? (width >= height ? "row" : "column");
}

/** Flips the visible orientation; flipping back to what the window shape suggests returns to auto. */
export function toggleOrientation(override: SplitOrientation | null, width: number, height: number): SplitOrientation | null {
  const next: SplitOrientation = resolveOrientation(override, width, height) === "row" ? "column" : "row";
  return next === resolveOrientation(null, width, height) ? null : next;
}

/** The divider's keyboard model: arrows step, Home/End go to the limits, Enter resets (null). */
export function keyLead(key: string, lead: number): number | null | undefined {
  switch (key) {
    case "ArrowLeft":
    case "ArrowUp":
      return lead - KEY_STEP;
    case "ArrowRight":
    case "ArrowDown":
      return lead + KEY_STEP;
    case "Home":
      return 0;
    case "End":
      return 1;
    case "Enter":
      return null;
    default:
      return undefined;
  }
}

/**
 * Whether a pointer-down in a pane should make it the active editing view. Finger scrolling never
 * moves focus, Undo or the pen target, and a read-only PDF view never becomes the edit target.
 */
export function activatesOnPointer(pointerType: string, side: SplitSide, pdf: boolean, fingerDraws = false): boolean {
  return (pointerType !== "touch" || fingerDraws) && !(pdf && side === 1);
}
