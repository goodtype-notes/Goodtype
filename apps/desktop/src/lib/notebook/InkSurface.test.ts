import { expect, it, vi } from "vitest";
import { transformWithOxc } from "vite";
import ink from "./InkSurface.svelte?raw";

it.each(["pointercancel", "lostpointercapture"])("hands the page back to the pen when an erase ends by %s", async event => {
  expect(ink).toContain(`on${event}={pointerCancel}`);
  // The node test environment cannot mount the canvas. Run the actual cancel handler with local
  // state: a side-button erase that already removed a stroke.
  const handler = ink.match(/  function pointerCancel\([\s\S]*?\r?\n  }\r?\n/)![0];
  const { code } = await transformWithOxc(handler, "pointerCancel.ts");
  const onEraseEnd = vi.fn();
  const initial = [{ id: "kept" }, { id: "erased" }];
  const surface = new Function("onEraseEnd", "initial", `
    let gesture = { kind: "erase", pointerId: 7, initial, initialSelection: ["kept"] };
    let localStrokes = [initial[0]], localSelection = [];
    const finishPointer = () => { gesture = null; };
    ${code}
    return { pointerCancel, state: () => ({ gesture, localStrokes, localSelection }) };
  `)(onEraseEnd, initial);

  surface.pointerCancel({ pointerId: 7 });
  expect(surface.state()).toEqual({ gesture: null, localStrokes: initial, localSelection: ["kept"] });
  expect(onEraseEnd).toHaveBeenCalledOnce();
  // The capture loss that follows a finished gesture must not hand the tool back twice.
  surface.pointerCancel({ pointerId: 7 });
  expect(onEraseEnd).toHaveBeenCalledOnce();
});

it("commits a held stroke as ink if the recognition handler is absent at lift", async () => {
  const handler = ink.match(/  function pointerUp\([\s\S]*?\r?\n  }\r?\n/)![0];
  const { code } = await transformWithOxc(handler, "pointerUp.ts");
  const onStrokeFinalized = vi.fn();
  const surface = new Function("onStrokeFinalized", `
    let gesture = { kind: "draw", pointerId: 7, points: [1, 2], strokeTool: "pen", shapePreview: {} };
    let localStrokes = [], strokeCount = 0, status;
    const onInkShapeRecognized = undefined, onStrokeMetrics = undefined, straighten = false;
    const sample = () => 3, calibration = {}, smoothPoints = p => p, quantizePoints = p => p;
    const completedStroke = (tool, points) => ({ tool, points });
    const notice = key => key, toolMessage = tool => tool, finishPointer = () => {};
    ${code}
    return { pointerUp, strokes: () => localStrokes };
  `)(onStrokeFinalized);
  surface.pointerUp({ pointerId: 7, preventDefault() {} });
  expect(surface.strokes()).toEqual([{ tool: "pen", points: [1, 2, 3] }]);
  expect(onStrokeFinalized).toHaveBeenCalledExactlyOnceWith(surface.strokes()[0]);
});
