import { describe, expect, it, vi } from "vitest";
import { transformWithOxc } from "vite";
import { focusTarget, moveByOne, moveIntoGap, sameOrder, selectRange, toggleSelection } from "./pageOverview";

const order = ["a", "b", "c", "d", "e"];

describe("page overview selection", () => {
  it("selects a range in either direction", () => {
    expect(selectRange(order, "b", "d")).toEqual(["b", "c", "d"]);
    expect(selectRange(order, "d", "b")).toEqual(["b", "c", "d"]);
    expect(selectRange(order, "gone", "c")).toEqual(["c"]);
  });

  it("toggles one page in and out", () => {
    expect(toggleSelection(["a"], "c")).toEqual(["a", "c"]);
    expect(toggleSelection(["a", "c"], "a")).toEqual(["c"]);
  });
});

describe("page overview reordering", () => {
  it("drops one page into a gap", () => {
    expect(moveIntoGap(order, ["a"], 3)).toEqual(["b", "c", "a", "d", "e"]);
    expect(moveIntoGap(order, ["e"], 0)).toEqual(["e", "a", "b", "c", "d"]);
    expect(moveIntoGap(order, ["c"], 3)).toEqual(order);
  });

  it("moves a scattered selection together, in notebook order", () => {
    expect(moveIntoGap(order, ["d", "b"], 5)).toEqual(["a", "c", "e", "b", "d"]);
    expect(moveIntoGap(order, ["b", "d"], 0)).toEqual(["b", "d", "a", "c", "e"]);
  });

  it("moves by one place with the keyboard and stops at the ends", () => {
    expect(moveByOne(order, ["c"], -1)).toEqual(["a", "c", "b", "d", "e"]);
    expect(moveByOne(order, ["c"], 1)).toEqual(["a", "b", "d", "c", "e"]);
    expect(moveByOne(order, ["b", "c"], 1)).toEqual(["a", "d", "b", "c", "e"]);
    expect(moveByOne(order, ["a"], -1)).toEqual(order);
    expect(moveByOne(order, ["e"], 1)).toEqual(order);
  });

  it("compares orders", () => {
    expect(sameOrder(order, [...order])).toBe(true);
    expect(sameOrder(order, moveByOne(order, ["c"], 1))).toBe(false);
  });
});

describe("page overview focus", () => {
  it("walks a two-column grid and clamps at its ends", () => {
    expect(focusTarget("ArrowRight", 0, 5, 2)).toBe(1);
    expect(focusTarget("ArrowDown", 1, 5, 2)).toBe(3);
    expect(focusTarget("ArrowDown", 3, 5, 2)).toBe(4);
    expect(focusTarget("ArrowUp", 1, 5, 2)).toBe(0);
    expect(focusTarget("End", 0, 5, 2)).toBe(4);
    expect(focusTarget("Enter", 0, 5, 2)).toBeNull();
  });
});

describe("page overview mouse press", () => {
  // The node test environment cannot mount the overview. Run its actual press handlers with
  // local state, and route each event the way the markup binds it.
  async function overview() {
    const source = (await import("./PageOverview.svelte?raw")).default;
    const handlers = source.match(/  let press: Press \| null = null;[\s\S]*?(?=  \/\*\* Which gap)/)![0];
    const { code } = await transformWithOxc(handlers, "press.ts");
    const surface = new Function("order", "selected", `
      const MOUSE_DRAG_PX = 4, HOLD_MS = 350, HOLD_SLOP_PX = 8;
      let dragIds = [], dragGap = null;
      const updateGap = () => {}, edgeScroll = () => {}, requestAnimationFrame = () => 1, cancelAnimationFrame = () => {};
      ${code}
      return { pressStart, pressMove, pressEnd, dragIds: () => dragIds, named: name => eval(name) };
    `)(order, []);
    const windowHandler = (event: string) => {
      const name = source.match(new RegExp(`<svelte:window[^>]*\\bon${event}=\\{(\\w+)\\}`))?.[1];
      return name ? surface.named(name) as (event: unknown) => void : () => {};
    };
    const tile = () => {
      let captured: number | null = null;
      return {
        setPointerCapture: vi.fn((id: number) => { captured = id; }),
        releasePointerCapture: (id: number) => { if (captured === id) captured = null; },
        hasPointerCapture: (id: number) => captured === id,
      };
    };
    const mouse = (target: unknown, x: number, buttons = 1) =>
      ({ button: 0, buttons, pointerId: 1, pointerType: "mouse", clientX: x, clientY: 0, currentTarget: target, preventDefault() {} });
    return { surface, windowHandler, tile, mouse };
  }

  it("starts the next reorder after a release outside the pressed tile", async () => {
    const { surface, windowHandler, tile, mouse } = await overview();
    const a = tile(), b = tile();
    surface.pressStart(mouse(a, 0), "a");
    // Released on the grid around the tiles: only the window sees this pointerup.
    windowHandler("pointerup")(mouse(null, 3, 0));
    surface.pressStart(mouse(b, 100), "b");
    surface.pressMove(mouse(b, 110));
    expect(b.setPointerCapture).toHaveBeenCalledWith(1);
    expect(surface.dragIds()).toEqual(["b"]);
  });

  it("does not start a drag when a stale press is hovered with no button down", async () => {
    const { surface, tile, mouse } = await overview();
    const a = tile(), b = tile();
    surface.pressStart(mouse(a, 0), "a");
    // Released outside the window: no pointerup arrives anywhere. Later the mouse passes over.
    surface.pressMove(mouse(a, 20, 0));
    expect(a.setPointerCapture).not.toHaveBeenCalled();
    surface.pressStart(mouse(b, 100), "b");
    surface.pressMove(mouse(b, 110));
    expect(surface.dragIds()).toEqual(["b"]);
  });

  it("ends a press when its tile loses capture, but not when a child hands capture to the tile", async () => {
    vi.useFakeTimers();
    try {
      const { surface, tile, mouse } = await overview();
      const source = (await import("./PageOverview.svelte?raw")).default;
      const lost = surface.named(source.match(/onlostpointercapture=\{(\w+)\}/)![1]) as (event: unknown) => void;
      const a = tile();
      const pen = { ...mouse(a, 0), pointerType: "pen", type: "pointerdown" };
      surface.pressStart(pen, "a");
      vi.advanceTimersByTime(350);
      expect(surface.dragIds()).toEqual(["a"]);
      lost({ ...pen, type: "lostpointercapture", target: { child: true } });
      expect(surface.dragIds()).toEqual(["a"]);
      lost({ ...pen, type: "lostpointercapture", target: a });
      expect(surface.dragIds()).toEqual([]);
    } finally {
      vi.useRealTimers();
    }
  });
});
