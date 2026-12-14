<script lang="ts">
  import { flushSync, untrack } from "svelte";
  import { t } from "../i18n";
  import { clampZoom, pannedScroll, screenToViewport, type Point } from "../geometry/coordinates";
  import type { PageGeometry } from "../model";
  import { createTouchInertia } from "../geometry/touchInertia";
  import { pdfPageGeometries } from "./document";
  import PdfBackground from "./PdfBackground.svelte";
  import { anchorAt, clampPageNumber, clampScroll, fitWidthZoom, layoutPdf, nearbyPages, pageIndexAt, scrollFor, PDF_PAD, type PdfAnchor } from "./splitPdfLayout";

  /** A read-only view of one imported PDF, with its own page, zoom and scroll position. */
  let { root, sourcePath, initialPage, touchGlide, reducedMotion, onPage }: {
    root: string;
    sourcePath: string;
    initialPage: number;
    touchGlide: number;
    reducedMotion: boolean;
    onPage?: (page: number) => void;
  } = $props();

  const PALM_REJECTION_MS = 500;

  let scroller = $state<HTMLDivElement>();
  let geometries = $state.raw<PageGeometry[]>([]);
  let failure = $state<string | null>(null);
  let attempt = $state(0);
  let client = $state({ width: 0, height: 0 });
  let scroll = $state({ x: 0, y: 0 });
  /** Null follows the pane width. */
  let manualZoom = $state<number | null>(null);
  let page = $state(1);
  /** A jump keeps its page number until the reader scrolls away, even if the page cannot reach the top. */
  let jumped: Point | null = null;

  const ready = $derived(geometries.length > 0 && client.width > 0);
  const zoom = $derived(manualZoom ?? fitWidthZoom(geometries, client.width));
  const layout = $derived(layoutPdf(geometries, zoom, client.width));
  const nearby = $derived.by(() => {
    const [first, last] = nearbyPages(layout, scroll.y, client.height);
    return layout.pages.slice(first, last + 1).map((box, offset) => ({ ...box, number: first + offset + 1 }));
  });

  // Derived, so a parent re-passing the same document does not reload it and lose the place.
  const source = $derived(JSON.stringify([root, sourcePath]));

  $effect(() => {
    const request = JSON.parse(source) as [string, string];
    void attempt;
    let cancelled = false;
    geometries = [];
    failure = null;
    manualZoom = null;
    pdfPageGeometries(...request).then(
      loaded => {
        if (cancelled) return;
        geometries = loaded;
        untrack(() => { if (client.width > 0) goTo(initialPage); else page = clampPageNumber(initialPage, loaded.length); });
      },
      error => { if (!cancelled) failure = String(error); },
    );
    return () => { cancelled = true; stopGestures(); };
  });

  $effect(() => {
    const requested = initialPage;
    untrack(() => { if (ready && clampPageNumber(requested, geometries.length) !== page) goTo(requested); });
  });

  $effect(() => {
    if (!scroller) return;
    const target = scroller;
    const observer = new ResizeObserver(() => resize(target));
    observer.observe(target);
    return () => observer.disconnect();
  });

  function resize(target: HTMLDivElement) {
    const next = { width: target.clientWidth, height: target.clientHeight };
    // A hidden pane (the other view maximised) keeps its position for when it returns.
    if (!next.width || !next.height) return;
    if (!geometries.length) { client = next; return; }
    if (!client.width) {
      client = next;
      goTo(page);
      return;
    }
    const anchor = anchorAt(layout, { x: client.width / 2, y: PDF_PAD }, scroll);
    client = next;
    flushSync();
    moveTo(scrollFor(layout, anchor, { x: next.width / 2, y: PDF_PAD }));
  }

  function moveTo(next: Point) {
    if (!scroller) return;
    const bounded = clampScroll(next, layout, client);
    scroller.scrollLeft = bounded.x;
    scroller.scrollTop = bounded.y;
    scroll = { x: scroller.scrollLeft, y: scroller.scrollTop };
    if (jumped) jumped = { ...scroll };
  }

  function showPage(next: number) {
    if (next === page) return;
    page = next;
    onPage?.(next);
  }

  function goTo(requested: number) {
    stopGlide();
    const next = clampPageNumber(requested, geometries.length);
    showPage(next);
    if (!ready) return;
    flushSync();
    jumped = { ...scroll };
    moveTo({ x: (layout.width - client.width) / 2, y: layout.pages[next - 1].top - PDF_PAD });
  }

  function scrolled() {
    if (!scroller || !scroller.clientWidth) return;
    scroll = { x: scroller.scrollLeft, y: scroller.scrollTop };
    if (jumped && Math.abs(scroll.y - jumped.y) < 1 && Math.abs(scroll.x - jumped.x) < 1) return;
    jumped = null;
    if (ready) showPage(pageIndexAt(layout, scroll.y + client.height / 2) + 1);
  }

  /** Changes the zoom (null fits the width) while the anchored page point stays under `at`. */
  function setZoom(next: number | null, at: Point = { x: client.width / 2, y: client.height / 2 }, anchor?: PdfAnchor) {
    if (!ready || !scroller) return;
    const fixed = anchor ?? anchorAt(layout, at, { x: scroller.scrollLeft, y: scroller.scrollTop });
    manualZoom = next === null ? null : clampZoom(next);
    flushSync();
    moveTo(scrollFor(layout, fixed, at));
  }

  // Pointer pan and pinch. Pen and finger both move the sheet; nothing here can edit it.
  const pointers = new Map<number, { point: Point; pen: boolean }>();
  let pan: { id: number; pointer: Point; scroll: Point; last: Point; time: number; velocity: Point } | null = null;
  let pinch: { distance: number; zoom: number; anchor: PdfAnchor } | null = null;
  let lastPenAt = -Infinity;
  const { start: glide, stop: stopGlide } = createTouchInertia(() => scroller, () => ({touchGlide, reducedMotion}));
  let dragging = $state(false);

  function local(event: { clientX: number; clientY: number }): Point {
    return screenToViewport({ x: event.clientX, y: event.clientY }, scroller!.getBoundingClientRect());
  }

  function fingers() {
    const [a, b] = [...pointers.values()].map(entry => entry.point);
    return { distance: Math.max(Math.hypot(a.x - b.x, a.y - b.y), 1), middle: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 } };
  }

  function startPan(id: number, point: Point) {
    pan = { id, pointer: point, scroll: { x: scroller!.scrollLeft, y: scroller!.scrollTop }, last: point, time: performance.now(), velocity: { x: 0, y: 0 } };
  }

  function pointerDown(event: PointerEvent) {
    event.stopPropagation();
    if (event.pointerType === "pen") lastPenAt = event.timeStamp;
    if (!ready || !scroller || event.button > 1) return;
    const point = local(event);
    // The scrollbars keep their own drag.
    if (point.x >= client.width || point.y >= client.height) return;
    // Keeps keyboard focus, and with it Undo, in the pane being written in.
    event.preventDefault();
    stopGlide();
    const pen = event.pointerType === "pen";
    const penDown = [...pointers.values()].some(entry => entry.pen);
    if (event.pointerType === "touch" && (penDown || event.timeStamp - lastPenAt < PALM_REJECTION_MS)) return;
    if (pen) { pointers.clear(); pinch = null; }
    if (pointers.size >= 2) return;
    pointers.set(event.pointerId, { point, pen });
    scroller.setPointerCapture(event.pointerId);
    dragging = true;
    jumped = null;
    if (pointers.size === 1) { startPan(event.pointerId, point); return; }
    pan = null;
    const { distance, middle } = fingers();
    pinch = { distance, zoom, anchor: anchorAt(layout, middle, { x: scroller.scrollLeft, y: scroller.scrollTop }) };
  }

  function pointerMove(event: PointerEvent) {
    if (event.pointerType === "pen") lastPenAt = event.timeStamp;
    const entry = pointers.get(event.pointerId);
    if (!entry || !scroller) return;
    event.preventDefault();
    event.stopPropagation();
    entry.point = local(event);
    if (pinch && pointers.size === 2) {
      const { distance, middle } = fingers();
      setZoom(pinch.zoom * distance / pinch.distance, middle, pinch.anchor);
      return;
    }
    if (pan?.id !== event.pointerId) return;
    const now = performance.now();
    const elapsed = Math.max(now - pan.time, 1);
    pan.velocity = {
      x: pan.velocity.x * 0.35 - (entry.point.x - pan.last.x) / elapsed * 0.65,
      y: pan.velocity.y * 0.35 - (entry.point.y - pan.last.y) / elapsed * 0.65,
    };
    pan.last = entry.point;
    pan.time = now;
    moveTo(pannedScroll(pan.scroll, pan.pointer, entry.point));
  }

  function pointerEnd(event: PointerEvent) {
    if (event.pointerType === "pen") lastPenAt = event.timeStamp;
    if (!pointers.delete(event.pointerId)) return;
    event.stopPropagation();
    const released = pan?.id === event.pointerId ? pan : null;
    pan = null;
    pinch = null;
    dragging = pointers.size > 0;
    const [remaining] = pointers;
    // Lifting one of two fingers carries on as a pan.
    if (remaining) startPan(remaining[0], remaining[1].point);
    else if (released && event.type === "pointerup" && event.pointerType !== "mouse" && performance.now() - released.time < 80) glide(released.velocity);
  }

  function stopGestures() {
    stopGlide();
    pointers.clear();
    pan = pinch = null;
    dragging = false;
  }

  function wheel(event: WheelEvent) {
    // The editing pane zooms and pulls new pages on wheel; none of that may start here.
    event.stopPropagation();
    stopGlide();
    jumped = null;
    if (!event.ctrlKey) return;
    event.preventDefault();
    setZoom(zoom * Math.exp(-event.deltaY * 0.01), local(event));
  }

  function keyDown(event: KeyboardEvent) {
    if (event.ctrlKey && ["+", "=", "-", "0"].includes(event.key)) {
      event.preventDefault();
      setZoom(event.key === "0" ? null : zoom * (event.key === "-" ? 0.8 : 1.25));
    } else if (!event.ctrlKey && ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "PageUp", "PageDown", "Home", "End", " "].includes(event.key)) {
      stopGlide();
      jumped = null;
    } else return;
    event.stopPropagation();
  }

  function pageEntered(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    if (input.value.trim()) goTo(Number(input.value));
    input.value = String(page);
  }

  const keepFocus = (event: PointerEvent) => event.preventDefault();
</script>

<section class="split-pdf" aria-label={$t("library.pdfPages")}>
  <!-- A scrolling region has to take focus so the keyboard can move it. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    bind:this={scroller}
    class="scroller"
    class:dragging
    role="region"
    aria-label={$t("workspace.pageOf", { value2: page, value4: geometries.length })}
    tabindex="0"
    onscroll={scrolled}
    onwheel={wheel}
    onkeydown={keyDown}
    onpointerdown={pointerDown}
    onpointermove={pointerMove}
    onpointerup={pointerEnd}
    onpointercancel={pointerEnd}
    onlostpointercapture={pointerEnd}
    oncontextmenu={event => event.preventDefault()}
  >
    {#if failure !== null}
      <div class="message" role="alert">
        <p>{$t("workspace.couldNotLoadPage", { value1: failure })}</p>
        <button type="button" onpointerdown={event => event.stopPropagation()} onclick={() => attempt++}>{$t("handoff.retry")}</button>
      </div>
    {:else if !ready}
      <p class="message" role="status">{$t("workspace.loadingPage")}</p>
    {:else}
      <div class="content" style:width="{layout.width}px" style:height="{layout.height}px">
        {#each nearby as box (`${root}\0${sourcePath}\0${box.number}`)}
          <div class="sheet" style:left="{box.left}px" style:top="{box.top}px" style:width="{box.width}px" style:height="{box.height}px">
            <PdfBackground {root} {sourcePath} page={box.number} widthPt={geometries[box.number - 1].widthPt} {zoom} />
          </div>
        {/each}
      </div>
    {/if}
  </div>

  {#if ready}
    <div class="bar">
      <button type="button" disabled={page <= 1} aria-label={$t("workspace.goToPage2", { pageNumber: Math.max(page - 1, 1) })} title={$t("workspace.goToPage2", { pageNumber: Math.max(page - 1, 1) })} onpointerdown={keepFocus} onclick={() => goTo(page - 1)}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="m15 5-7 7 7 7" /></svg>
      </button>
      <input inputmode="numeric" aria-label={$t("workspace.goToPage")} value={page} onchange={pageEntered} onfocus={event => event.currentTarget.select()} onkeydown={event => { event.stopPropagation(); if (event.key === "Enter") pageEntered(event); }} />
      <span class="count">/ {geometries.length}</span>
      <button type="button" disabled={page >= geometries.length} aria-label={$t("workspace.goToPage2", { pageNumber: Math.min(page + 1, geometries.length) })} title={$t("workspace.goToPage2", { pageNumber: Math.min(page + 1, geometries.length) })} onpointerdown={keepFocus} onclick={() => goTo(page + 1)}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="m9 5 7 7-7 7" /></svg>
      </button>
      <span class="spacer"></span>
      <button type="button" aria-label={$t("workspace.zoomOut")} title={$t("workspace.zoomOut")} onpointerdown={keepFocus} onclick={() => setZoom(zoom * 0.8)}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12h14" /></svg>
      </button>
      <button type="button" class="percent" aria-pressed={manualZoom === null} aria-label={$t("split.fitWidth")} title={$t("split.fitWidth")} onpointerdown={keepFocus} onclick={() => setZoom(null)}>{Math.round(zoom * 100)}%</button>
      <button type="button" aria-label={$t("workspace.zoomIn")} title={$t("workspace.zoomIn")} onpointerdown={keepFocus} onclick={() => setZoom(zoom * 1.25)}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 5v14M5 12h14" /></svg>
      </button>
    </div>
  {/if}
</section>

<style>
  .split-pdf {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    width: 100%;
    height: 100%;
    color: var(--text);
  }
  .scroller {
    flex: 1;
    min-height: 0;
    overflow: auto;
    overflow-anchor: none;
    overscroll-behavior: contain;
    scrollbar-gutter: stable;
    touch-action: none;
    user-select: none;
    cursor: grab;
  }
  .scroller.dragging { cursor: grabbing; }
  .content { position: relative; }
  .sheet {
    position: absolute;
    overflow: hidden;
    background: #fff;
    box-shadow: 0 1px 4px rgb(0 0 0 / 35%);
  }
  .message {
    display: grid;
    gap: 8px;
    justify-items: center;
    margin: 0;
    padding: 24px 16px;
    color: var(--muted);
    font-size: var(--text-md);
    text-align: center;
    overflow-wrap: anywhere;
  }
  .message p { margin: 0; }
  .bar {
    order: -1;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 2px;
    padding: 2px 6px;
    background: var(--panel);
    font-size: var(--text-md);
    font-variant-numeric: tabular-nums;
  }
  .spacer { flex: 1; }
  button {
    display: grid;
    place-items: center;
    min-width: 40px;
    height: 40px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: inherit;
    font: inherit;
    touch-action: manipulation;
  }
  button:hover:not(:disabled) { background: var(--wash); }
  button:disabled { opacity: 0.4; }
  .percent { min-width: 56px; }
  svg {
    width: 20px;
    height: 20px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  input {
    width: 4ch;
    box-sizing: content-box;
    padding: 6px 4px;
    border: 0;
    border-radius: var(--radius);
    background: var(--wash);
    color: inherit;
    font: inherit;
    text-align: center;
  }
  .count { padding: 0 4px; color: var(--muted); }
</style>
