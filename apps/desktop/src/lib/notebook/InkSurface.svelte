<script module lang="ts">
  import type { ShapeView as TakenShapeView } from "./pageView";

  /**
   * The whole shapes one erase gesture has taken. Shapes live above the ink surface, so while
   * the pen is down they are only hidden through the page's shape-erase preview; they leave the
   * page together with the gesture's ink, once, on release, or reappear if it is cancelled.
   */
  export class TakenShapes {
    readonly ids = new Set<string>();
    readonly #preview: (preview: ReadonlyMap<string, TakenShapeView[]> | null) => void;
    constructor(preview: (preview: ReadonlyMap<string, TakenShapeView[]> | null) => void) {
      this.#preview = preview;
    }

    /** Hide one more shape; false when this gesture had already taken it. */
    take(id: string): boolean {
      if (this.ids.has(id)) return false;
      this.ids.add(id);
      this.#preview(this.removal());
      return true;
    }

    /** Each taken shape mapped to no pieces: the same shape-erase result a precise cut hands over. */
    removal(): Map<string, TakenShapeView[]> {
      return new Map([...this.ids].map((id) => [id, []]));
    }

    /** Stop hiding; a finished gesture has handed the shapes over first, a cancelled one has not. */
    clear(): void {
      if (this.ids.size === 0) return;
      this.ids.clear();
      this.#preview(null);
    }
  }
</script>

<script lang="ts">
  import { shapeMessage, toolMessage } from "../i18n/labels";
  import { t, notice, renderMessage, type UiText } from "../i18n";
  import type { Point } from "../geometry/coordinates";
  import {
    boundedRasterScale,
    screenToPage,
    visiblePageRegion,
    zoomTier,
  } from "../geometry/coordinates";
  import {
    DEFAULT_INK_Z_INDEX,
    type ShapeStyle,
    type Stroke,
    type StrokePattern,
    type StrokePoint,
  } from "../model";
  import {
    maximumSampleGap,
    type StrokePerformance,
  } from "../ink/metrics";
  import {
    barrelInContact,
    DEFAULT_PRESSURE_CALIBRATION,
    eraserInHand,
    DEFAULT_POINTER_MAPPING,
    normalizePointerSample,
    pointerRole,
    quantizePoints,
    smoothPoints,
    type InkTool,
    type PointerMapping,
    type PressureCalibration,
  } from "../ink/pipeline";
  import { LiveInkOutline, type InkPolygon, type LiveInkStyle } from "../ink/pattern";
  import { limitedTaper, outlinePath } from "../ink/outline";
  import type { PaintedStratum } from "../ink/paint";
  import { preparedStrata } from "../ink/prepare";
  import { onDestroy } from "svelte";
  import { finishInkPreview, inkPreviewBounds, previewMatrix, type InkPreview } from "../ink/preview";
  import { straightenStroke } from "../ink/straighten";
  import type { EraserMode, EraserReach } from "../settings";
  import { eraseThrough, foldReplacements, INK_LAYER_LIMITS, type EraserSweep } from "../ink/erase";
  import { eraseShapesThrough } from "../shape/erase";
  import type { ShapeView } from "./pageView";
  import {
    followHeldLine,
    nudgeHeldLine,
    shapeFromDrag,
    shapeDashArray,
    shapeCaps,
    shapePath,
    splineFromPoints,
    type ShapeDraft,
    type ShapeKind,
  } from "../shape/geometry";
  import { closedOutline, recognizeHeldShape } from "../shape/recognize";
  import { SNAP_RADIUS_SCREEN_PT, snapPoint, snapTargets } from "../shape/snap";
  import {
    hitStroke,
    moveSelected,
    scaleSelected,
    selectStrokesInLasso,
    selectionBounds,
    transformedPoint,
  } from "../ink/selection";

  type Props = {
    lassoTargets?: import("./lasso").LassoTargets;
    onLassoSelect?: (polygon: Point[], strokeIds: string[]) => void;
    showSelectionBounds?: boolean;
    strokes?: Stroke[];
    strokePreview?: InkPreview | null;
    newStrokeZIndex?: number;
    objectZIndices?: number[];
    selectedStrokeIds?: string[];
    pageWidthPt: number;
    pageHeightPt: number;
    zoom?: number;
    zooming?: boolean;
    tool?: InkTool;
    color?: string;
    widthPt?: number;
    /** Whether the active nib varies its width with stylus pressure. */
    pressure?: boolean;
    /** Fraction of the stroke's length over which each end tapers to a point. */
    taper?: number;
    taperLengthWidths?: number;
    /** Solid, dashed, or dotted; resolved into the stroke at pen-up. */
    pattern?: StrokePattern;
    /** Gap factor for the pattern, resolved into the stroke with it. */
    patternSpacing?: number;
    /** Ink opacity for the active tool, 0–1. */
    opacity?: number;
    /** Snap an almost-straight stroke to the line it was aiming for, on release. */
    straighten?: boolean;
    shapeKind?: ShapeKind;
    shapeStyle?: ShapeStyle;
    shapeConstrain?: boolean;
    /** Line ends and rectangle corners meet nearby shape ends; Alt bypasses it. */
    shapeEndSnap?: boolean;
    /** Snaps a dragged ink selection to the objects on the page; Alt bypasses it. */
    moveSnap?: import("../geometry/alignSnap").ObjectMoveSnap;
    drawAndHoldShapes?: boolean;
    heldLineMinimumPt?: number;
    eraseRadiusPt?: number;
    /** Highlighter-only leaves pen ink and shapes alone. */
    eraserReach?: EraserReach;
    /** Whole strokes, or only the ink under the eraser (ADR 0037). */
    eraserMode?: EraserMode;
    /** Strokes the precise eraser may cut; ink the page protects as a whole is left alone. */
    erasable?: (stroke: Stroke) => boolean;
    calibration?: PressureCalibration;
    pointerMapping?: PointerMapping;
    /// The topmost shape the eraser reaches at this point, if any. Shapes live above this
    /// component, so it asks rather than holding them.
    shapeAt?: (point: Point, reachPt: number) => { id: string; zIndex: number } | null;
    /** Shapes the precise eraser may cut. Absent on a page that is not being edited. */
    shapes?: ShapeView[];
    /** What the shapes look like mid-gesture: each cut shape and its pieces, or null when done. */
    onShapeErasePreview?: (preview: ReadonlyMap<string, ShapeView[]> | null) => void;
    /** On pen-up: each shape the eraser cut or took whole, and the pieces (none) that replace it. */
    onShapesErased?: (replaced: ReadonlyMap<string, ShapeView[]>) => void;
    /** Fires as an erase gesture lifts, whether or not it reached anything. */
    onEraseEnd?: () => void;
    /** An erase began from the pen's eraser end or side button while another tool was held. */
    onEraserEngaged?: () => void;
    onDrawingStart?: (pointerId: number, current: () => boolean) => void;
    onStrokeFinalized?: (stroke: Stroke) => void;
    onShapeFinalized?: (shape: ShapeDraft) => void;
    onInkShapeRecognized?: (stroke: Stroke, shape: ShapeDraft) => void;
    /** `replaced` maps each stroke a precise erase changed to the fragments now standing for it. */
    onStrokesChange?: (strokes: Stroke[], replaced?: ReadonlyMap<string, string[]>) => void;
    onSelectionChange?: (strokeIds: string[]) => void;
    onStrokeMetrics?: (metrics: StrokePerformance) => void;
  };

  let {
    lassoTargets = { handwriting: true, highlighter: true, shapes: true, images: true, text: true },
    onLassoSelect,
    showSelectionBounds = true,
    strokes = [],
    strokePreview = null,
    newStrokeZIndex = 1_000_001,
    objectZIndices = [],
    selectedStrokeIds = [],
    pageWidthPt,
    pageHeightPt,
    zoom = 1,
    zooming = false,
    tool = "select",
    color = "#16212b",
    widthPt = 2,
    pressure = true,
    taper = 0,
    taperLengthWidths = 3,
    pattern = "solid",
    patternSpacing = 1,
    opacity = 1,
    straighten = false,
    shapeKind = "line",
    shapeStyle = {
      strokeColor: "#16212b",
      strokeWidthPt: 2,
      fillColor: null,
      opacity: 1,
    },
    shapeConstrain = false,
    shapeEndSnap = true,
    moveSnap,
    drawAndHoldShapes = true,
    heldLineMinimumPt = 6,
    eraseRadiusPt = 8,
    eraserReach = "everything",
    eraserMode = "stroke",
    erasable,
    calibration = DEFAULT_PRESSURE_CALIBRATION,
    pointerMapping = DEFAULT_POINTER_MAPPING,
    shapeAt,
    shapes,
    onShapeErasePreview,
    onShapesErased,
    onEraseEnd,
    onEraserEngaged,
    onDrawingStart,
    onStrokeFinalized,
    onShapeFinalized,
    onInkShapeRecognized,
    onStrokesChange,
    onSelectionChange,
    onStrokeMetrics,
  }: Props = $props();

  let surface = $state<HTMLDivElement>();
  let immediateCanvas = $state<HTMLCanvasElement>();
  let status = $state<UiText>(notice("workspace.noInkSelected"));
  let strokeCount = $state(0);
  let eraserCursor = $state<Point | null>(null);
  let eraserPressed = $state(false);
  // `$state.raw` rather than `$state`: the array is always replaced, never mutated in place, so
  // deep-proxying five thousand strokes and their samples would be pure cost.
  let localStrokes = $state.raw<Stroke[]>([]);
  let localSelection = $state.raw<string[]>([]);
  let localPreview = $state.raw<InkPreview | null>(null);
  /** Fragments a precise erase is still cutting; they paint as runs of their own until pen-up. */
  let liveInk = $state.raw<ReadonlySet<string> | undefined>(undefined);
  let eraseFrame = 0;
  const preview = $derived(strokePreview ?? localPreview);
  const previewIds = $derived(preview?.ids);
  const previewScale = $derived(preview?.scale ?? 1);
  let paintedTransform = $state<string | undefined>();
  $effect(() => { if (preview) paintedTransform = previewMatrix(preview); });

  type Gesture =
    | {
        kind: "draw";
        pointerId: number;
        points: StrokePoint[];
        strokeTool: "pen" | "highlighter";
        startedAt: number;
        feedbackMs: number | null;
        holdAnchor: Point;
        holdSince: number;
        shapePreview: ShapeDraft | null;
        nudgeAnchor: Point | null;
        /** Ends a snapped held line may meet, gathered once as it snaps. */
        snapTargets: Point[];
        snapRing: Point | null;
        /** Live geometry kept between frames, and the canvas paths built from its stable runs. */
        live: LiveInkOutline | null;
        livePaths: Map<InkPolygon[], { path: Path2D; count: number }>;
      }
    | {
        kind: "shape";
        pointerId: number;
        start: Point;
        points: StrokePoint[];
        constrain: boolean;
        preview: ShapeDraft | null;
        /** Ends a line or rectangle corner may meet, gathered once at pointerdown. */
        snapTargets: Point[];
        /** Where the moving end has snapped to, if anywhere. */
        endSnap: Point | null;
        /** The point the feedback ring marks: the snapped start, then the snapped end. */
        snapRing: Point | null;
      }
    | { kind: "lasso"; pointerId: number; points: Point[] }
    | {
        kind: "erase";
        pointerId: number;
        initial: Stroke[];
        initialSelection: string[];
        precise: PreciseGesture | null;
        /** Whole shapes taken so far; null for the precise eraser, which cuts them instead. */
        taken: TakenShapes | null;
      }
    | {
        kind: "move";
        pointerId: number;
        start: Point;
        initial: Stroke[];
      }
    | {
        kind: "scale";
        pointerId: number;
        anchor: Point;
        startDistance: number;
        initial: Stroke[];
      };

  /** The precise eraser's path not yet cut, and what it has cut so far in this gesture. */
  type PreciseGesture = {
    last: Point;
    pending: EraserSweep[];
    replaced: Map<string, string[]>;
    limited: boolean;
    /** The page's shapes as this gesture has cut them so far, and their lineage. */
    shapes: ShapeView[];
    shapesReplaced: Map<string, string[]>;
  };

  let gesture: Gesture | null = null;
  let holdTimer: ReturnType<typeof setTimeout> | undefined;
  let splineFrame: number | undefined;
  const MAX_IMMEDIATE_CANVAS_PIXELS = 12_000_000;
  /** Live ink a little past the window edge still shows while the page settles. */
  const LIVE_CANVAS_MARGIN_PT = 24;
  const SHAPE_HOLD_MS = 500;
  const SHAPE_SNAP_DEGREES = 15;
  const SHAPE_HOLD_DRIFT_PT = 4;
  // Once a held closed shape has snapped, the hand relaxes and the tip creeps; only a deliberate
  // move past this many screen points goes back to freehand. A held line follows the pen instead.
  const SHAPE_RELEASE_DRIFT_PT = 14;

  $effect(() => {
    // Reads `strokes`, never `localStrokes`: now that the local copy is reactive, reading it here
    // would make this effect depend on its own output, and every freshly drawn stroke would be
    // wiped by a re-run before the parent had committed it back.
    localStrokes = strokes;
    strokeCount = strokes.length;
    localSelection = selectedStrokeIds.slice();
    pageWidthPt;
    pageHeightPt;
    const canvas = immediateCanvas;
    if (!canvas) return;
    redrawImmediate();
  });

  /**
   * Committed ink as SVG rather than canvas. Zoom becomes a transform the browser
   * composites during gestures; the page refreshes its raster after zoom settles. Only filled
   * outlines can be merged like this; stroked polylines could not.
   */
  // The hairline floor follows zoom in half-octave tiers, not every pinch step: with a per-step
  // floor every page rebuilt and re-joined all of its outlines dozens of times a second.
  // svelte-ignore state_referenced_locally
  let inkZoomTier = $state(zoomTier(zoom));
  $effect(() => {
    // Keep edits reactive, but retain the current hairline geometry throughout a zoom.
    if (!zooming) inkZoomTier = zoomTier(zoom);
  });
  let committedStrata = $state.raw<PaintedStratum[]>([]);
  $effect(() => {
    const current = localStrokes;
    const boundaries = objectZIndices;
    const floor = 0.5 / inkZoomTier;
    const selected = previewIds;
    const scale = previewScale;
    const live = liveInk;
    let cancelled = false;
    void preparedStrata(current, boundaries, floor, selected, scale, live).then(result => {
      if (!cancelled) {
        committedStrata = result;
        paintedTransform = preview ? previewMatrix(preview) : undefined;
      }
    });
    return () => { cancelled = true; };
  });
  const selectedBounds = $derived(inkPreviewBounds(localStrokes, localSelection, preview));
  const eraserRadiusOnPage = $derived(eraseRadiusPt / zoom);

  /**
   * Re-fit the live canvas to what is on screen, at the resolution the zoom actually shows.
   *
   * Dormant pages need no backing bitmap. Covering only the visible part of the page keeps live
   * ink crisp near one screen of pixels at any zoom. Allocate as a gesture starts, never during
   * a pinch or a committed-stroke update.
   */
  function fitCanvasToView(canvas: HTMLCanvasElement): void {
    if (!surface) return;
    const page = { width: Math.max(pageWidthPt, 1), height: Math.max(pageHeightPt, 1) };
    const region = visiblePageRegion(
      surface.getBoundingClientRect(),
      { left: 0, top: 0, width: window.innerWidth, height: window.innerHeight },
      page,
      LIVE_CANVAS_MARGIN_PT,
    );
    if (!region) return;
    const renderScale = boundedRasterScale(
      region,
      (window.devicePixelRatio || 1) * Math.max(zoom, 0.01),
      MAX_IMMEDIATE_CANVAS_PIXELS,
    );
    canvas.style.left = `${region.x}px`;
    canvas.style.top = `${region.y}px`;
    canvas.style.width = `${region.width}px`;
    canvas.style.height = `${region.height}px`;
    const pixelWidth = Math.ceil(region.width * renderScale);
    const pixelHeight = Math.ceil(region.height * renderScale);
    if (canvas.width !== pixelWidth || canvas.height !== pixelHeight) {
      canvas.width = pixelWidth;
      canvas.height = pixelHeight;
    }
    canvas
      .getContext("2d")
      ?.setTransform(renderScale, 0, 0, renderScale, -region.x * renderScale, -region.y * renderScale);
  }

  function pagePoint(event: PointerEvent): Point {
    if (!surface) return { x: 0, y: 0 };
    const bounds = surface.getBoundingClientRect();
    return screenToPage(
      { x: event.clientX, y: event.clientY },
      { left: bounds.left, top: bounds.top },
      { pageOriginX: 0, pageOriginY: 0, zoom },
    );
  }

  function sample(event: PointerEvent): StrokePoint {
    if (!surface) {
      return { x: 0, y: 0, pressure: 0, timeMs: 0, tiltX: 0, tiltY: 0 };
    }
    const bounds = surface.getBoundingClientRect();
    return normalizePointerSample(
      event,
      { left: bounds.left, top: bounds.top },
      { pageOriginX: 0, pageOriginY: 0, zoom },
      { width: pageWidthPt, height: pageHeightPt },
      calibration,
    );
  }

  function pointerDown(event: PointerEvent): void {
    updateEraserCursor(event);
    const role = pointerRole(event, tool, pointerMapping);
    if (role === "ignore" || gesture) return;
    event.preventDefault();
    if (role === "shape" && !onShapeFinalized && !onDrawingStart) {
      status = notice("workspace.shapesRequireActivePage");
      return;
    }
    if (immediateCanvas) fitCanvasToView(immediateCanvas);

    surface?.focus({ preventScroll: true });
    surface?.setPointerCapture(event.pointerId);
    if (role === "erase") {
      if (tool !== "eraser") onEraserEngaged?.();
      eraserPressed = true;
      const point = pagePoint(event);
      const precise = eraserMode === "precise"
        ? { last: point, pending: [], replaced: new Map<string, string[]>(), limited: false,
          shapes: shapes ?? [], shapesReplaced: new Map<string, string[]>() }
        : null;
      gesture = {
        kind: "erase",
        pointerId: event.pointerId,
        initial: localStrokes,
        initialSelection: localSelection,
        precise,
        taken: precise ? null : new TakenShapes((preview) => onShapeErasePreview?.(preview)),
      };
      if (precise) sweepEraser(precise, [point]);
      else eraseAt(gesture.taken!, point);
      return;
    }
    if (role === "draw") {
      const drawGesture: Extract<Gesture, { kind: "draw" }> = {
        kind: "draw",
        pointerId: event.pointerId,
        points: [sample(event)],
        strokeTool: tool === "highlighter" ? "highlighter" : "pen",
        startedAt: performance.now(),
        feedbackMs: null,
        holdAnchor: pagePoint(event),
        holdSince: performance.now(),
        shapePreview: null,
        nudgeAnchor: null,
        snapTargets: [],
        snapRing: null,
        live: null,
        livePaths: new Map(),
      };
      gesture = drawGesture;
      onDrawingStart?.(event.pointerId, () => gesture === drawGesture);
      armHoldPreview(drawGesture);
      redrawImmediate();
      requestAnimationFrame(() => {
        drawGesture.feedbackMs = performance.now() - drawGesture.startedAt;
      });
      return;
    }
    if (role === "shape") {
      const pressed = sample(event);
      const targets = shapeKind === "line" || shapeKind === "rectangle" ? endSnapTargets() : [];
      const startSnap = snappedEnd(targets, pressed, event);
      const point = startSnap ? { ...pressed, x: startSnap.x, y: startSnap.y } : pressed;
      gesture = {
        kind: "shape",
        pointerId: event.pointerId,
        start: point,
        points: [point],
        constrain: shapeConstrain || event.shiftKey,
        preview: null,
        snapTargets: targets,
        endSnap: null,
        snapRing: startSnap,
      };
      const shapeGesture = gesture;
      onDrawingStart?.(event.pointerId, () => gesture === shapeGesture);
      redrawImmediate();
      return;
    }
    if (role === "lasso") {
      gesture = { kind: "lasso", pointerId: event.pointerId, points: [pagePoint(event)] };
      redrawImmediate();
      return;
    }

    beginSelectionGesture(event);
  }

  function beginSelectionGesture(event: PointerEvent): void {
    const point = pagePoint(event);
    const bounds = selectionBounds(localStrokes, localSelection);
    if (!surface) return;
    const handleRadius = parseFloat(getComputedStyle(surface).getPropertyValue("--selection-hit-radius")) / zoom;
    if (
      bounds &&
      Math.hypot(point.x - bounds.right, point.y - bounds.bottom) <= handleRadius
    ) {
      gesture = {
        kind: "scale",
        pointerId: event.pointerId,
        anchor: { x: bounds.left, y: bounds.top },
        startDistance: Math.max(
          Math.hypot(bounds.right - bounds.left, bounds.bottom - bounds.top),
          1,
        ),
        initial: localStrokes,
      };
      return;
    }

    const hit = hitStroke(localStrokes, point, 6 / zoom);
    const insideSelection =
      bounds &&
      point.x >= bounds.left &&
      point.x <= bounds.right &&
      point.y >= bounds.top &&
      point.y <= bounds.bottom;
    if (!hit && !insideSelection) {
      setSelection([]);
      return;
    }
    if (hit && !localSelection.includes(hit.id)) setSelection([hit.id]);
    gesture = {
      kind: "move",
      pointerId: event.pointerId,
      start: point,
      initial: localStrokes,
    };
    moveSnap?.begin([], localSelection);
  }

  function pointerMove(event: PointerEvent): void {
    updateEraserCursor(event);
    // Holding the barrel button and then touching down sends no second pointerdown: the press
    // began in the air. The gesture starts on the move that brings the tip onto the glass.
    if (!gesture && barrelInContact(event)) {
      pointerDown(event);
      return;
    }
    if (!gesture || event.pointerId !== gesture.pointerId) return;
    event.preventDefault();
    if (gesture.kind === "draw") {
      const events = event.getCoalescedEvents?.() ?? [];
      for (const next of events.length > 0 ? events : [event]) {
        gesture.points.push(sample(next));
      }
      updateHoldPreview(gesture, event);
    } else if (gesture.kind === "shape") {
      const events = event.getCoalescedEvents?.() ?? [];
      for (const next of events.length > 0 ? events : [event]) {
        gesture.points.push(sample(next));
      }
      gesture.constrain = shapeConstrain || event.shiftKey;
      gesture.endSnap = snappedEnd(gesture.snapTargets, gesture.points.at(-1) ?? gesture.start, event);
      gesture.snapRing = gesture.endSnap;
      // A line, rectangle or ellipse is two points of arithmetic and can follow the pointer
      // exactly. A spline is a curve fit over every sample so far, which is far too much to
      // repeat per pointer event on a pen reporting hundreds a second — so it re-fits once a
      // frame, and is fitted exactly once more on release, which is the one that gets stored.
      if (shapeKind === "spline") requestSplinePreview(gesture);
      else gesture.preview = shapeDraft(gesture);
    } else if (gesture.kind === "lasso") {
      gesture.points.push(pagePoint(event));
    } else if (gesture.kind === "erase") {
      if (gesture.precise) {
        const events = event.getCoalescedEvents?.() ?? [];
        sweepEraser(gesture.precise, (events.length > 0 ? events : [event]).map(pagePoint));
      } else if (gesture.taken) eraseAt(gesture.taken, pagePoint(event));
    } else if (gesture.kind === "move") {
      const point = pagePoint(event);
      const delta = { x: point.x - gesture.start.x, y: point.y - gesture.start.y };
      localPreview = { ids: localSelection, delta: moveSnap ? moveSnap.adjust(delta, event.altKey) : delta,
        scale: 1, anchor: { x: 0, y: 0 } };
    } else {
      const point = pagePoint(event);
      const distance = Math.hypot(point.x - gesture.anchor.x, point.y - gesture.anchor.y);
      localPreview = { ids: localSelection, delta: { x: 0, y: 0 },
        anchor: gesture.anchor, scale: Math.max(0.05, distance / gesture.startDistance) };
    }
    requestImmediate();
  }

  function pointerUp(event: PointerEvent): void {
    if (!gesture || event.pointerId !== gesture.pointerId) return;
    event.preventDefault();
    if (gesture.kind === "draw") {
      const commitStartedAt = performance.now();
      // Straighten before quantising, so the snapped angle is rounded once rather than twice, and
      // store the result: what is committed is the straightened stroke, not a flag to reinterpret.
      const lifted = sample(event);
      const smoothed = smoothPoints(
        gesture.points.concat(lifted),
        calibration.smoothing,
      );
      const heldShape = onInkShapeRecognized && gesture.shapePreview
        ? heldLineFollowing(gesture, gesture.shapePreview, lifted, event)
        : null;
      const points = quantizePoints(
        heldShape ? smoothed : straighten ? straightenStroke(smoothed) : smoothed,
      );
      const stroke = completedStroke(gesture.strokeTool, points);
      if (heldShape && onInkShapeRecognized) {
        status = notice("workspace.convertedHeldInkTo", { "kind": shapeMessage(heldShape.geometry.kind) });
        onInkShapeRecognized(stroke, heldShape);
      } else {
        localStrokes = [...localStrokes, stroke];
        strokeCount = localStrokes.length;
        status = notice("workspace.addedStroke", { "tool": toolMessage(stroke.tool) });
        onStrokeFinalized?.(stroke);
      }
      onStrokeMetrics?.({
        sampleCount: points.length,
        maxSampleGapMs: maximumSampleGap(points),
        activeFeedbackMs:
          gesture.feedbackMs ?? performance.now() - gesture.startedAt,
        commitMs: performance.now() - commitStartedAt,
      });
    } else if (gesture.kind === "shape") {
      const lifted = sample(event);
      const finalGesture = {
        ...gesture,
        points: [...gesture.points, lifted],
        constrain: shapeConstrain || event.shiftKey,
        endSnap: snappedEnd(gesture.snapTargets, lifted, event),
      };
      const draft = shapeDraft(finalGesture);
      if (!onShapeFinalized) {
        status = notice("workspace.shapesRequireActivePage");
      } else if (draft) {
        status = notice("workspace.added", { "kind": shapeMessage(draft.geometry.kind) });
        onShapeFinalized(draft);
      } else {
        status = notice("workspace.shapeWasTooSmallToAdd");
      }
    } else if (gesture.kind === "lasso") {
      const polygon = gesture.points.concat(pagePoint(event));
      const ids = selectStrokesInLasso(localStrokes, polygon,
        stroke => stroke.tool === "highlighter" ? lassoTargets.highlighter : lassoTargets.handwriting);
      localSelection = ids;
      if (onLassoSelect) onLassoSelect(polygon, ids);
      else setSelection(ids);
    } else if (gesture.kind === "erase") {
      const precise = gesture.precise;
      if (precise) {
        // Cut the last stretch now rather than on a frame that would arrive after the commit.
        sweepEraser(precise, [pagePoint(event)]);
        cancelEraseFrame();
        applyPreciseErase();
        status = preciseStatus(precise) ?? status;
        liveInk = undefined;
        if (precise.shapesReplaced.size > 0) {
          onShapesErased?.(shapePieces(precise));
          onShapeErasePreview?.(null);
        }
      }
      // Taken shapes and erased ink land in the same tick, so they form one commit and one undo step.
      if (gesture.taken && gesture.taken.ids.size > 0) {
        onShapesErased?.(gesture.taken.removal());
        gesture.taken.clear();
      }
      if (localStrokes !== gesture.initial) {
        onStrokesChange?.(localStrokes, precise?.replaced);
        onSelectionChange?.(localSelection);
      }
      finishPointer(event.pointerId);
      onEraseEnd?.();
      return;
    } else {
      if (localPreview && (gesture.kind === "move" || gesture.kind === "scale"))
        localStrokes = finishInkPreview(gesture.initial, localPreview);
      onStrokesChange?.(localStrokes);
      status =
        gesture.kind === "move"
          ? notice("counts.movedStrokes", { count: localSelection.length })
          : notice("counts.scaledStrokes", { count: localSelection.length });
    }
    finishPointer(event.pointerId);
  }

  function pointerCancel(event: PointerEvent): void {
    if (!gesture || event.pointerId !== gesture.pointerId) return;
    if (
      gesture.kind === "move" ||
      gesture.kind === "scale" ||
      gesture.kind === "erase"
    ) {
      localStrokes = gesture.initial;
      if (gesture.kind === "erase") localSelection = gesture.initialSelection;
    }
    const erasing = gesture.kind === "erase";
    finishPointer(event.pointerId);
    // A cancelled erase still ends the eraser engagement, like a finished one does.
    if (erasing) onEraseEnd?.();
  }

  function pointerLeave(): void {
    eraserCursor = null;
  }

  function updateEraserCursor(event: PointerEvent): void {
    const erasing =
      gesture?.kind === "erase" || eraserInHand(event, tool, pointerMapping);
    eraserCursor = erasing ? pagePoint(event) : null;
  }

  function finishPointer(pointerId: number): void {
    moveSnap?.end();
    clearHoldTimer();
    clearSplineFrame();
    cancelEraseFrame();
    liveInk = undefined;
    // A cancelled gesture leaves no pieces behind; a finished one has already handed them over.
    if (gesture?.kind === "erase" && gesture.precise?.shapesReplaced.size) onShapeErasePreview?.(null);
    if (gesture?.kind === "erase") gesture.taken?.clear();
    gesture = null;
    localPreview = null;
    eraserPressed = false;
    if (surface?.hasPointerCapture(pointerId)) surface.releasePointerCapture(pointerId);
    redrawImmediate();
  }

  /**
   * The eraser takes whole marks, and takes the one on top.
   *
   * Ink and shapes are held in different places, so the topmost of each is found separately and
   * then compared by the same z-index the renderer stacks them by. Without that, erasing ink drawn
   * over a shape would take the shape out from under it. A tie goes to the shape, which is the
   * case where a held mark was promoted and the two carry the same index by construction.
   */
  function eraseAt(taken: TakenShapes, point: Point): void {
    const highlighterOnly = eraserReach === "highlighter";
    const reaches = (stroke: Stroke) => !highlighterOnly || stroke.tool === "highlighter";
    // `shapeAt` searches the shapes as displayed, so a shape this gesture has hidden is not found
    // again and the eraser reaches what lies beneath it.
    const shape = highlighterOnly || !onShapesErased ? null : (shapeAt?.(point, eraserRadiusOnPage) ?? null);
    const stroke = hitStroke(localStrokes, point, eraserRadiusOnPage, reaches);
    if (!shape && !stroke) return;
    if (shape && (!stroke || shape.zIndex >= (stroke.zIndex ?? DEFAULT_INK_Z_INDEX))) {
      if (taken.take(shape.id)) status = notice("workspace.erasedOneShape");
      return;
    }
    // The stroke is already found; filtering it out by id spares a second search of the layer.
    const next = localStrokes.filter((candidate) => candidate.id !== stroke!.id);
    localStrokes = next;
    strokeCount = localStrokes.length;
    localSelection = localSelection.filter((id) =>
      localStrokes.some((stroke) => stroke.id === id),
    );
    redrawImmediate();
    status = notice("workspace.erasedOneCompleteStroke");
  }

  /** Queue the eraser's path since the last event. Ink is cut once a frame, never per sample. */
  function sweepEraser(precise: PreciseGesture, points: Point[]): void {
    for (const point of points) {
      precise.pending.push({ from: precise.last, to: point, radius: eraserRadiusOnPage });
      precise.last = point;
    }
    if (!eraseFrame) {
      eraseFrame = requestAnimationFrame(() => {
        eraseFrame = 0;
        applyPreciseErase();
      });
    }
  }

  function cancelEraseFrame(): void {
    if (eraseFrame) cancelAnimationFrame(eraseFrame);
    eraseFrame = 0;
  }

  /**
   * Cut every reachable stroke under the queued path. Unlike the whole-stroke eraser this takes
   * everything under it, not just the top mark, the way a real eraser takes every layer of ink.
   */
  function applyPreciseErase(): void {
    const precise = gesture?.kind === "erase" ? gesture.precise : null;
    if (!precise || precise.pending.length === 0) return;
    const sweeps = precise.pending;
    precise.pending = [];
    const highlighterOnly = eraserReach === "highlighter";
    if (!highlighterOnly) cutShapes(precise, sweeps);
    const result = eraseThrough(localStrokes, sweeps, {
      reaches: (stroke) => (!highlighterOnly || stroke.tool === "highlighter") && (erasable?.(stroke) ?? true),
      newId: () => crypto.randomUUID(),
      limits: INK_LAYER_LIMITS,
    });
    precise.limited ||= result.limited;
    if (result.strokes === localStrokes) return;
    foldReplacements(precise.replaced, result.replaced);
    liveInk = new Set([...precise.replaced.values()].flat());
    localStrokes = result.strokes;
    strokeCount = localStrokes.length;
    const remaining = new Set(localStrokes.map((stroke) => stroke.id));
    localSelection = localSelection.filter((id) => remaining.has(id));
  }

  /** Cut the page's shapes along the same path; they render elsewhere, so they go as a preview. */
  function cutShapes(precise: PreciseGesture, sweeps: EraserSweep[]): void {
    const result = eraseShapesThrough(precise.shapes, sweeps, () => crypto.randomUUID());
    if (result.shapes === precise.shapes) return;
    precise.shapes = result.shapes;
    foldReplacements(precise.shapesReplaced, result.replaced);
    onShapeErasePreview?.(shapePieces(precise));
  }

  function shapePieces(precise: PreciseGesture): Map<string, ShapeView[]> {
    const byId = new Map(precise.shapes.map((shape) => [shape.id, shape]));
    return new Map([...precise.shapesReplaced].map(([id, pieces]) =>
      [id, pieces.map((piece) => byId.get(piece)!).filter(Boolean)]));
  }

  /** One message for the whole gesture, announced once as it lifts. */
  function preciseStatus(precise: PreciseGesture): UiText | null {
    if (precise.limited) return notice("workspace.inkLimitReached");
    const outcomes = [...precise.replaced.values()];
    const cut = outcomes.filter((fragments) => fragments.length > 0).length;
    if (cut > 0) return notice("workspace.erasedPartOfStrokes", { count: cut });
    if (outcomes.length > 0) return notice("workspace.erasedStrokes", { count: outcomes.length });
    if (precise.shapesReplaced.size > 0) return notice("workspace.erasedTheShape");
    return null;
  }

  function setSelection(ids: string[]): void {
    localSelection = ids;
    status =
      ids.length === 0
        ? notice("workspace.noInkSelected")
        : notice("counts.selectedStrokes", { count: ids.length });
    onSelectionChange?.(ids);
    redrawImmediate();
  }

  function keyDown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      setSelection([]);
      return;
    }
    if (localSelection.length === 0) return;
    if (event.key === "Delete" || event.key === "Backspace") {
      event.preventDefault();
      const selected = new Set(localSelection);
      localStrokes = localStrokes.filter((stroke) => !selected.has(stroke.id));
      strokeCount = localStrokes.length;
      onStrokesChange?.(localStrokes);
      setSelection([]);
      status = notice("workspace.deletedSelectedInk");
      return;
    }
    const amount = event.shiftKey ? 10 : 1;
    const deltas: Record<string, Point> = {
      ArrowLeft: { x: -amount, y: 0 },
      ArrowRight: { x: amount, y: 0 },
      ArrowUp: { x: 0, y: -amount },
      ArrowDown: { x: 0, y: amount },
    };
    if (deltas[event.key]) {
      event.preventDefault();
      localStrokes = moveSelected(localStrokes, localSelection, deltas[event.key]);
      onStrokesChange?.(localStrokes);
      status = notice("workspace.movedSelectedInk");
      redrawImmediate();
      return;
    }
    if (event.key === "+" || event.key === "=" || event.key === "-") {
      event.preventDefault();
      const bounds = selectionBounds(localStrokes, localSelection);
      if (!bounds) return;
      localStrokes = scaleSelected(
        localStrokes,
        localSelection,
        { x: bounds.left, y: bounds.top },
        event.key === "-" ? 0.9 : 1.1,
      );
      onStrokesChange?.(localStrokes);
      status = notice("workspace.scaledSelectedInk");
      redrawImmediate();
    }
  }

  function redrawImmediate(): void {
    if (immediateFrame) cancelAnimationFrame(immediateFrame);
    immediateFrame = 0;
    const context = canvasContext(immediateCanvas);
    if (!context || !immediateCanvas) return;
    context.clearRect(0, 0, pageWidthPt, pageHeightPt);
    if (gesture?.kind === "draw") {
      if (gesture.shapePreview) {
        drawShapePreview(context, gesture.shapePreview);
        if (gesture.snapRing) drawSnapRing(context, gesture.snapRing);
      } else drawLiveStroke(context, gesture);
    } else if (gesture?.kind === "shape") {
      if (gesture.preview) drawShapePreview(context, gesture.preview);
      if (gesture.snapRing) drawSnapRing(context, gesture.snapRing);
    } else if (gesture?.kind === "lasso") {
      context.save();
      context.strokeStyle = "#206acb";
      context.lineWidth = 1;
      context.setLineDash([5, 4]);
      path(context, gesture.points.map(toCanvasPoint));
      context.stroke();
      context.restore();
    }
  }

  let immediateFrame = 0;
  function requestImmediate(): void {
    if (!immediateFrame) immediateFrame = requestAnimationFrame(() => redrawImmediate());
  }
  onDestroy(() => {
    // A selection drag the surface never gets to end (a page change unmounts it) must not leave its
    // guides on the page.
    if (gesture?.kind === "move") moveSnap?.end();
    if (immediateFrame) cancelAnimationFrame(immediateFrame);
    cancelEraseFrame();
    clearHoldTimer();
    clearSplineFrame();
  });

  /**
   * The stroke still under the pen. It lives on canvas because immediate feedback matters more
   * than crispness for the few milliseconds before release; on release it joins the SVG layer.
   * Same silhouette either way, so nothing shifts at the handover.
   *
   * The geometry is kept between frames (`LiveInkOutline`), so a frame rebuilds only the pieces
   * that can still change rather than the whole growing stroke.
   */
  function drawLiveStroke(context: CanvasRenderingContext2D, active: Extract<Gesture, { kind: "draw" }>): void {
    if (active.points.length === 0) return;
    const pen = active.strokeTool === "pen";
    const style: LiveInkStyle = {
      // Below roughly half a device pixel the fill has nothing to cover, so hairline ink stays
      // visible when zoomed far out instead of dropping out entirely.
      widthPt: Math.max(liveWidthPt(active.strokeTool), 0.5 / zoom),
      pressure,
      taper,
      taperMaximumPt: pen ? widthPt * taperLengthWidths : null,
      pattern: pen ? pattern : "solid",
      spacing: patternSpacing,
      round: pen,
    };
    if (!active.live?.matches(style)) {
      active.live = new LiveInkOutline(style);
      active.livePaths.clear();
    }
    const frame = active.live.update(active.points);
    // One compound path for the complete stroke, filled once: overlapping joins must not darken
    // translucent ink. Stable runs keep their path and only append polygons added since.
    const whole = new Path2D();
    let pending: InkPolygon[] = [];
    const flush = () => {
      if (pending.length > 0) whole.addPath(new Path2D(pending.map(outlinePath).join(" ")));
      pending = [];
    };
    for (const run of frame.runs) {
      if (!run.stable) {
        pending.push(...run.polygons);
        continue;
      }
      flush();
      let cached = active.livePaths.get(run.polygons);
      if (!cached) active.livePaths.set(run.polygons, cached = { path: new Path2D(), count: 0 });
      for (; cached.count < run.polygons.length; cached.count += 1) appendPolygon(cached.path, run.polygons[cached.count]);
      whole.addPath(cached.path);
    }
    flush();
    context.save();
    context.fillStyle = color;
    context.globalAlpha = Math.min(1, Math.max(0, opacity));
    context.fill(whole);
    context.restore();
  }

  /** The same subpath `outlinePath` writes: move, line through every vertex, close. */
  function appendPolygon(target: Path2D, polygon: InkPolygon): void {
    if (polygon.length === 0) return;
    target.moveTo(polygon[0].x, polygon[0].y);
    for (let index = 1; index < polygon.length; index += 1) target.lineTo(polygon[index].x, polygon[index].y);
    target.closePath();
  }

  function path(context: CanvasRenderingContext2D, points: Point[]): void {
    if (points.length === 0) return;
    context.beginPath();
    context.moveTo(points[0].x, points[0].y);
    for (const point of points.slice(1)) context.lineTo(point.x, point.y);
  }

  /** The highlighter sweeps wider than the width chip suggests; a pen writes at face value. */
  function liveWidthPt(strokeTool: "pen" | "highlighter"): number {
    return strokeTool === "highlighter" ? widthPt * 3 : widthPt;
  }

  function completedStroke(
    strokeTool: "pen" | "highlighter",
    points: StrokePoint[],
  ): Stroke {
    return {
      id: crypto.randomUUID(),
      zIndex: newStrokeZIndex,
      tool: strokeTool,
      color,
      widthPt: liveWidthPt(strokeTool),
      pattern: strokeTool === "pen" ? pattern : "solid",
      ...(strokeTool === "pen" && pattern !== "solid" && patternSpacing !== 1
        ? { patternSpacing }
        : {}),
      pressure,
      taper: strokeTool === "pen" ? limitedTaper(points, taper, widthPt * taperLengthWidths) : taper,
      opacity,
      groupId: null,
      points,
      transform: {
        translateX: 0,
        translateY: 0,
        scaleX: 1,
        scaleY: 1,
        rotation: 0,
      },
    };
  }

  function shapeDraft(
    active: Extract<Gesture, { kind: "shape" }>,
  ): ShapeDraft | null {
    if (shapeKind === "spline") {
      // Ending a freehand curve back where it began closes it, by the same rule that decides
      // whether a held mark was a ring — so a loop drawn deliberately and a loop recognised
      // from ink come out as the same shape.
      const { outline, closed } = closedOutline(active.points);
      return splineFromPoints(outline, shapeStyle, 1.5 / Math.max(zoom, 0.1), closed);
    }
    // A snapped end lands exactly on what it met; squaring or angle steps would pull it off.
    return shapeFromDrag(
      shapeKind,
      active.start,
      active.endSnap ?? active.points.at(-1) ?? active.start,
      shapeStyle,
      active.constrain && !active.endSnap,
    );
  }

  // A neighbour can become active while this same stroke is still down.
  // Count the time already held, without arming a timer on an uneditable page.
  $effect(() => {
    if (onInkShapeRecognized && gesture?.kind === "draw" && !gesture.shapePreview) {
      armHoldPreview(gesture);
    }
  });

  function armHoldPreview(active: Extract<Gesture, { kind: "draw" }>): void {
    clearHoldTimer();
    if (!drawAndHoldShapes || !onInkShapeRecognized || active.strokeTool !== "pen") return;
    holdTimer = setTimeout(() => {
      if (gesture !== active || !onInkShapeRecognized) return;
      active.shapePreview = recognizeHeldShape(
        smoothPoints(active.points, calibration.smoothing),
        shapeStyle,
        { snapDegrees: shapeConstrain ? SHAPE_SNAP_DEGREES : 0, minimumLineLengthPt: heldLineMinimumPt },
      )?.draft ?? null;
      if (active.shapePreview) {
        if (active.shapePreview.geometry.kind === "line") {
          active.snapTargets = endSnapTargets();
          if (!shapeConstrain) {
            const nudged = nudgeHeldLine(active.shapePreview);
            if (nudged !== active.shapePreview) active.nudgeAnchor = active.points.at(-1) ?? null;
            active.shapePreview = nudged;
          }
        }
        status = active.shapePreview.geometry.kind === "line"
          ? notice("workspace.releaseToUseLineMoveToAim")
          : notice("workspace.releaseToUseContinueDrawingToKeep", { "kind": shapeMessage(active.shapePreview.geometry.kind) });
        redrawImmediate();
      }
    }, Math.max(0, SHAPE_HOLD_MS - (performance.now() - active.holdSince)));
  }

  function updateHoldPreview(active: Extract<Gesture, { kind: "draw" }>, event: PointerEvent): void {
    const point = active.points.at(-1);
    if (!point) return;
    // A snapped line is being aimed, not abandoned: its end follows the pen until it lifts.
    if (active.shapePreview?.geometry.kind === "line") {
      active.shapePreview = heldLineFollowing(active, active.shapePreview, point, event);
      return;
    }
    const drift = active.shapePreview ? SHAPE_RELEASE_DRIFT_PT : SHAPE_HOLD_DRIFT_PT;
    if (Math.hypot(point.x - active.holdAnchor.x, point.y - active.holdAnchor.y) <= drift / zoom) return;
    active.holdAnchor = point;
    active.holdSince = performance.now();
    active.shapePreview = null;
    armHoldPreview(active);
  }

  /** A snapped held line with its end on the pen; any other held shape stays as it snapped. */
  function heldLineFollowing(
    active: Extract<Gesture, { kind: "draw" }>,
    held: ShapeDraft,
    pen: Point,
    event: PointerEvent,
  ): ShapeDraft {
    if (held.geometry.kind !== "line") return held;
    const snapped = snappedEnd(active.snapTargets, pen, event);
    active.snapRing = snapped;
    // Pen-up also calls this path. Ignore jitter until the writer deliberately re-aims.
    const anchor = active.nudgeAnchor;
    if (anchor && !snapped && Math.hypot(pen.x - anchor.x, pen.y - anchor.y) <= SHAPE_HOLD_DRIFT_PT / zoom) return held;
    active.nudgeAnchor = null;
    return followHeldLine(held, snapped ?? pen, shapeConstrain && !snapped);
  }

  /** The page points a line end or rectangle corner may meet; none while snapping is off. */
  function endSnapTargets(): Point[] {
    return shapeEndSnap ? snapTargets(shapes ?? []) : [];
  }

  /** Where `point` snaps to, or null when nothing is near, snapping is off or Alt is held. */
  function snappedEnd(targets: readonly Point[], point: Point, event: PointerEvent): Point | null {
    if (!shapeEndSnap || event.altKey || targets.length === 0) return null;
    return snapPoint(point, targets, SNAP_RADIUS_SCREEN_PT / zoom);
  }

  function clearHoldTimer(): void {
    if (holdTimer) clearTimeout(holdTimer);
    holdTimer = undefined;
  }

  function requestSplinePreview(active: Extract<Gesture, { kind: "shape" }>): void {
    if (splineFrame !== undefined) return;
    splineFrame = requestAnimationFrame(() => {
      splineFrame = undefined;
      if (gesture !== active) return;
      active.preview = shapeDraft(active);
      redrawImmediate();
    });
  }

  function clearSplineFrame(): void {
    if (splineFrame !== undefined) cancelAnimationFrame(splineFrame);
    splineFrame = undefined;
  }

  function drawShapePreview(
    context: CanvasRenderingContext2D,
    draft: ShapeDraft,
  ): void {
    context.save();
    context.translate(draft.x, draft.y);
    context.rotate((draft.rotation * Math.PI) / 180);
    context.strokeStyle = draft.style.strokeColor;
    context.lineWidth = Math.max(draft.style.strokeWidthPt, 0.5 / zoom);
    context.lineCap = "round";
    context.lineJoin = "round";
    context.globalAlpha = draft.style.opacity;
    context.setLineDash(shapeDashArray(draft.style) ?? []);
    const { shaft, caps, startTrim } = shapeCaps(draft.geometry, draft.style);
    if (caps.length > 0) context.lineWidth = draft.style.strokeWidthPt;
    context.lineDashOffset = (draft.style.patternOffsetPt ?? 0) + startTrim;
    const path = new Path2D(shaft ? shapePath(shaft) : undefined);
    const closed =
      draft.geometry.kind === "rectangle" ||
      draft.geometry.kind === "ellipse" ||
      (draft.geometry.kind === "spline" && draft.geometry.closed);
    if (closed && draft.style.fillColor) {
      context.fillStyle = draft.style.fillColor;
      context.fill(path);
    }
    context.stroke(path);
    context.setLineDash([]);
    context.lineWidth = draft.style.strokeWidthPt;
    context.fillStyle = draft.style.strokeColor;
    for (const cap of caps) {
      const mark = new Path2D(cap.path);
      if (cap.kind === "arrow" || cap.kind === "dot") context.fill(mark);
      else context.stroke(mark);
    }
    context.restore();
  }

  /** A small ring on the end a dragged point has met. It is feedback only and never stored. */
  function drawSnapRing(context: CanvasRenderingContext2D, point: Point): void {
    if (!surface) return;
    context.save();
    context.strokeStyle = getComputedStyle(surface).getPropertyValue("--selection-color").trim();
    context.lineWidth = 1.5 / zoom;
    context.beginPath();
    context.arc(point.x, point.y, 4 / zoom, 0, Math.PI * 2);
    context.stroke();
    context.restore();
  }

  function toCanvasPoint(point: Point): Point {
    return point;
  }

  function canvasContext(
    canvas: HTMLCanvasElement | undefined,
  ): CanvasRenderingContext2D | null {
    return canvas?.getContext("2d") ?? null;
  }
</script>

{#each committedStrata as stratum (stratum.key)}
  <svg
    class="committed"
    style:z-index={stratum.zIndex}
    viewBox={`0 0 ${pageWidthPt} ${pageHeightPt}`}
    width={pageWidthPt}
    height={pageHeightPt}
    aria-hidden="true"
  >
    {#each stratum.paths as painted (painted.key)}
      <path d={painted.d} transform={painted.selected ? paintedTransform : undefined} fill={painted.color} fill-opacity={painted.opacity} fill-rule="nonzero" />
    {/each}
  </svg>
{/each}
<canvas
  width="1"
  height="1"
  bind:this={immediateCanvas}
  class="immediate"
  style:z-index={tool === "highlighter" && newStrokeZIndex < 0 ? newStrokeZIndex : 2147483645}
  aria-hidden="true"
></canvas>
<div
  bind:this={surface}
  class="ink-surface"
  style:--selection-scale={1 / zoom}
  class:eraser-active={tool === "eraser" || eraserCursor !== null}
  class:shape-active={tool === "shape"}
  style:width={`${pageWidthPt}px`}
  style:height={`${pageHeightPt}px`}
  role="button"
  aria-label={$t("workspace.inkCanvasStrokesArrowKeysMoveSelected", { "strokeCount": strokeCount, "value2": renderMessage(status, $t) })}
  tabindex="0"
  onpointerdown={pointerDown}
  onpointermove={pointerMove}
  onpointerleave={pointerLeave}
  onpointerup={pointerUp}
  onpointercancel={pointerCancel}
  onlostpointercapture={pointerCancel}
  oncontextmenu={(event) => {
    // Windows turns the pen's barrel button into a right-click; on the page it is a tool.
    if (event instanceof PointerEvent && event.pointerType === "pen") event.preventDefault();
  }}
  onkeydown={keyDown}
>
  {#if showSelectionBounds && selectedBounds}
    <svg
      class="selection-overlay"
      style:--selection-scale={1 / zoom}
      viewBox={`0 0 ${pageWidthPt} ${pageHeightPt}`}
      width={pageWidthPt}
      height={pageHeightPt}
      aria-hidden="true"
    >
      <rect class="selection-box"
        x={selectedBounds.left}
        y={selectedBounds.top}
        width={selectedBounds.right - selectedBounds.left}
        height={selectedBounds.bottom - selectedBounds.top}
        fill="none"
      />
      <circle class="selection-dot"
        cx={selectedBounds.right}
        cy={selectedBounds.bottom}
      />
    </svg>
  {/if}
  {#if eraserCursor}
    <svg
      class="eraser-cursor"
      class:pressed={eraserPressed}
      viewBox={`0 0 ${pageWidthPt} ${pageHeightPt}`}
      width={pageWidthPt}
      height={pageHeightPt}
      aria-hidden="true"
    >
      <circle
        class="eraser-cursor-halo"
        cx={eraserCursor.x}
        cy={eraserCursor.y}
        r={eraserRadiusOnPage}
        stroke-width={3.5 / zoom}
      />
      <circle
        class="eraser-cursor-ring"
        cx={eraserCursor.x}
        cy={eraserCursor.y}
        r={eraserRadiusOnPage}
        stroke-width={1.5 / zoom}
      />
    </svg>
  {/if}
</div>

<p class="status" aria-live="polite">{renderMessage(status, $t)}</p>

<style>
  .ink-surface {
    position: absolute;
    inset: 0;
    z-index: 2147483646;
    overflow: hidden;
    background: transparent;
    outline: 0;
    touch-action: none;
    user-select: none;
  }

  .ink-surface:focus-visible {
    outline: calc(var(--selection-focus-stroke) * var(--selection-scale)) solid var(--selection-color);
    outline-offset: calc(var(--selection-focus-stroke) * var(--selection-scale));
  }

  .ink-surface.eraser-active {
    cursor: none;
  }

  .ink-surface.shape-active {
    cursor: crosshair;
  }

  canvas,
  .selection-overlay,
  .eraser-cursor {
    position: absolute;
    inset: 0;
    display: block;
  }

  .immediate { pointer-events: none; }

  /* Ink is painted here; input is handled by the surface itself, which sits above it. */
  .committed {
    position: absolute;
    inset: 0;
    display: block;
    pointer-events: none;
  }

  .selection-overlay {
    pointer-events: none;
  }

  .eraser-cursor {
    pointer-events: none;
  }

  .eraser-cursor-halo {
    fill: rgb(125 135 149 / 8%);
    stroke: rgb(255 255 255 / 80%);
  }

  .eraser-cursor-ring {
    fill: none;
    stroke: #7d8795;
  }

  .eraser-cursor.pressed .eraser-cursor-halo {
    /* See-through on purpose: the ink about to go must stay visible. Not --accent-tint, which is solid. */
    fill: rgb(47 111 219 / 10%);
    stroke: rgb(255 255 255 / 90%);
  }

  .eraser-cursor.pressed .eraser-cursor-ring {
    stroke: var(--paper-select);
  }

  .status {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
