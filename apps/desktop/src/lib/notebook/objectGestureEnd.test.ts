import { describe, expect, it } from "vitest";
import { endGesture } from "./objectGestureEnd";

describe("object gesture end", () => {
  it("commits the final pointer-up sample", () => {
    const start = 10;
    const release = 22;
    expect(endGesture("pointerup", start, release)).toEqual({ kind: "commit", value: 22 });
  });

  it("does not commit when the release sample matches the start", () => {
    expect(endGesture("pointerup", 10, 10)).toEqual({ kind: "none", value: 10 });
  });

  it.each(["pointercancel", "lostpointercapture"])("reverts on %s", (eventType) => {
    expect(endGesture(eventType, 10, 22)).toEqual({ kind: "revert", value: 10 });
  });
});
