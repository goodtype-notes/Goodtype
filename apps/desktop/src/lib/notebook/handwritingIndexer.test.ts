import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createHandwritingIndexer } from "./handwritingIndexer";

describe("handwriting indexer", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("waits for quiet input, then works through stale pages one at a time", async () => {
    let remaining = 2;
    const step = vi.fn(async (prefer: string | null) => {
      remaining -= 1;
      return { indexed: prefer ?? "page-002", remaining, paused: null };
    });
    const indexer = createHandwritingIndexer({ step, preferredPage: () => "page-001", enabled: () => true });
    indexer.input();
    await vi.advanceTimersByTimeAsync(9_000);
    indexer.input();
    await vi.advanceTimersByTimeAsync(9_000);
    expect(step).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1_000);
    expect(step).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1_000);
    expect(step).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(step).toHaveBeenCalledTimes(2);
  });

  it("backs off in a saver mode and does nothing while off", async () => {
    const step = vi.fn(async () => ({ indexed: null, remaining: 3, paused: "saver" as const }));
    let enabled = false;
    const indexer = createHandwritingIndexer({ step, preferredPage: () => null, enabled: () => enabled });
    indexer.input();
    await vi.advanceTimersByTimeAsync(30_000);
    expect(step).not.toHaveBeenCalled();
    enabled = true;
    indexer.input();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(step).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(step).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(step).toHaveBeenCalledTimes(2);
    indexer.stop();
    await vi.advanceTimersByTimeAsync(600_000);
    expect(step).toHaveBeenCalledTimes(2);
  });
});
