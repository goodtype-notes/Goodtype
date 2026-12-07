import type { IndexStep } from "../ipc/notebook";

/**
 * Background handwriting recognition (ADR 0056), paced so it never competes with the pen.
 *
 * Nothing runs until input has been quiet for `idleMs`. Then one page at a time is recognized,
 * the page in view first; any input in between pushes the next page back by a full quiet period.
 * A power pause (battery or energy saver) waits `pausedMs` and asks again. A failure stops the
 * run until the next input, so a page that cannot be recognized is not retried in a loop.
 */
export function createHandwritingIndexer(options: {
  step: (prefer: string | null) => Promise<IndexStep>;
  preferredPage: () => string | null;
  enabled: () => boolean;
  onIndexed?: (pageId: string) => void;
  idleMs?: number;
  betweenMs?: number;
  pausedMs?: number;
}) {
  const idleMs = options.idleMs ?? 10_000;
  const betweenMs = options.betweenMs ?? 1_000;
  const pausedMs = options.pausedMs ?? 120_000;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let running = false;
  let stopped = false;
  let lastInput = 0;

  function clear() {
    if (timer) clearTimeout(timer);
    timer = undefined;
  }

  function arm(delay: number) {
    clear();
    if (!stopped && options.enabled()) timer = setTimeout(() => void run(), delay);
  }

  async function run() {
    timer = undefined;
    if (running || stopped || !options.enabled()) return;
    running = true;
    const started = lastInput;
    try {
      const result = await options.step(options.preferredPage());
      if (stopped) return;
      if (result.indexed) options.onIndexed?.(result.indexed);
      if (lastInput !== started) arm(idleMs);
      else if (result.paused) arm(pausedMs);
      else if (result.remaining > 0) arm(result.indexed ? betweenMs : idleMs);
    } catch {
      // Wait for the next input rather than retrying a failing page.
    } finally {
      running = false;
    }
  }

  return {
    /** Any pen, touch, mouse or key input: hold off, and look again after a quiet period. */
    input() {
      lastInput += 1;
      arm(idleMs);
    },
    /** Look for stale pages after a quiet period, e.g. on opening a notebook. */
    start() {
      arm(idleMs);
    },
    stop() {
      stopped = true;
      clear();
    },
  };
}
