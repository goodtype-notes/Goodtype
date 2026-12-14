<script lang="ts">
  import type { Snippet } from "svelte";
  import { t } from "../i18n";
  import {
    activatesOnPointer, clampLead, defaultShare, keyLead, resolveOrientation, toggleOrientation,
    type SplitOrientation, type SplitSide,
  } from "./splitLayout";

  let { primary, secondary, picker, choosing = null, split, fingerDraws = false, pdf, active, titles, onClose, onChoose, onActivate }: {
    picker?: Snippet; choosing?: SplitSide | null;
    primary: Snippet; secondary: Snippet; fingerDraws?: boolean; split: boolean; pdf: boolean; active: SplitSide;
    titles: [string, string];
    onClose: (side: SplitSide) => void; onChoose: (side: SplitSide) => void; onActivate: (side: SplitSide) => void;
  } = $props();

  // View-only layout state. It lives here, not in the session: none of it is canonical.
  let root: HTMLDivElement | undefined = $state();
  let width = $state(0);
  let height = $state(0);
  let share: number | null = $state(null);
  let swapped = $state(false);
  let maximized: SplitSide | null = $state(null);
  let orientationOverride: SplitOrientation | null = $state(null);
  let dragging = $state(false);

  const orientation = $derived(resolveOrientation(orientationOverride, width, height));
  const size = $derived(orientation === "row" ? width : height);
  const primaryShare = $derived(share ?? defaultShare(pdf));
  // Share of whichever pane sits first on screen; the divider's position and value.
  const lead = $derived(clampLead(swapped ? 1 - primaryShare : primaryShare, size));
  const shown = $derived(split ? maximized : null);
  // A new split starts unswapped and with both views visible.
  $effect(() => {
    if (choosing !== null) maximized = null;
    if (!split) { swapped = false; maximized = null; share = null; orientationOverride = null; }
  });
  const sideShare =(side: SplitSide) => (swapped ? (side === 0 ? 1 - lead : lead) : (side === 0 ? lead : 1 - lead));

  function setLead(next: number | null) {
    if (next === null) { share = null; return; }
    const clamped = clampLead(next, size);
    share = swapped ? 1 - clamped : clamped;
  }

  // Capture phase and no preventDefault: the same pen-down still starts its stroke in the pane.
  function activateFromPointer(side: SplitSide, event: PointerEvent) {
    if (split && side !== choosing && side !== active && activatesOnPointer(event.pointerType, side, pdf, fingerDraws)) onActivate(side);
  }
  function activateFromFocus(side: SplitSide) {
    if (split && side !== choosing && side !== active && !(pdf && side === 1)) onActivate(side);
  }

  function leadAt(event: PointerEvent): number {
    const rect = root!.getBoundingClientRect();
    return orientation === "row"
      ? (event.clientX - rect.left) / Math.max(1, rect.width)
      : (event.clientY - rect.top) / Math.max(1, rect.height);
  }
  function startDrag(event: PointerEvent) {
    if (!root || event.button !== 0) return;
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    dragging = true;
  }
  function moveDrag(event: PointerEvent) {
    if (dragging) setLead(leadAt(event));
  }
  function endDrag(event: PointerEvent) {
    if (!dragging) return;
    dragging = false;
    const target = event.currentTarget as HTMLElement;
    if (target.hasPointerCapture(event.pointerId)) target.releasePointerCapture(event.pointerId);
  }
  function dividerKey(event: KeyboardEvent) {
    const next = keyLead(event.key, lead);
    if (next === undefined) return;
    event.preventDefault();
    setLead(next);
  }

  function toggleMaximize(side: SplitSide) {
    maximized = maximized === side ? null : side;
  }
</script>

{#snippet header(side: SplitSide)}
  <header class="pane-header">
    <span class="focus-mark" aria-hidden="true"></span>
    {#if choosing === side}
      <strong class="picker-title">{$t("split.open")}</strong>
    {:else}
    <button class="pane-title" type="button" title={$t("split.choose")} disabled={choosing !== null} onclick={() => onChoose(side)}>
      <span class="title-text">{titles[side]}</span>
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="m7 10 5 5 5-5" /></svg>
    </button>
    {/if}
    <div class="pane-actions">
      {#if choosing === null}
      <button
        type="button"
        aria-label={shown === side ? $t("split.restore") : $t("split.maximize")}
        title={shown === side ? $t("split.restore") : $t("split.maximize")}
        aria-pressed={shown === side}
        onclick={() => toggleMaximize(side)}
      >
        {#if shown === side}
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5" /></svg>
        {:else}
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" /></svg>
        {/if}
      </button>
      {/if}
      {#if choosing === side || (choosing === null && (!pdf || side === 1))}
      <button type="button" aria-label={choosing === side ? $t("split.cancel") : $t("split.close")} title={choosing === side ? $t("split.cancel") : $t("split.close")} onclick={() => onClose(side)}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18" /></svg>
      </button>
      {/if}
    </div>
  </header>
{/snippet}

<div
  bind:this={root}
  bind:clientWidth={width}
  bind:clientHeight={height}
  class="split-layout"
  class:split
  class:column={orientation === "column"}
  class:dragging
  data-orientation={orientation}
>
  <!-- The primary view is rendered once, outside every block, so toggling split, swapping,
       maximizing or changing orientation never remounts it. -->
  <section
    class="pane"
    class:active={split && active === 0}
    class:lead={split && !swapped}
    class:trail={split && swapped}
    class:collapsed={shown === 1}
    style:order={swapped ? 2 : 0}
    style:flex-grow={split && shown === null ? sideShare(0) : 1}
    aria-label={split ? $t("split.first") : undefined}
    onpointerdowncapture={(event) => activateFromPointer(0, event)}
    onfocusin={() => activateFromFocus(0)}
  >
    {#if split}{@render header(0)}{/if}
    <div class="pane-body" inert={choosing === 0}>{@render primary()}</div>
    {#if choosing === 0 && picker}<div class="picker-body">{@render picker()}</div>{/if}
  </section>

  {#if split}
    <div class="divider" class:collapsed={shown !== null}>
      <!-- A focusable separator is an ARIA window splitter, an interactive widget. -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
      <div
        class="divider-bar"
        role="separator"
        tabindex="0"
        aria-label={$t("split.resize")}
        title={$t("split.resize")}
        aria-orientation={orientation === "row" ? "vertical" : "horizontal"}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(lead * 100)}
        onpointerdown={startDrag}
        onpointermove={moveDrag}
        onpointerup={endDrag}
        onpointercancel={endDrag}
        ondblclick={() => setLead(null)}
        onkeydown={dividerKey}
      ></div>
      <div class="divider-tools">
        <button type="button" aria-label={$t("split.swap")} title={$t("split.swap")} onclick={() => (swapped = !swapped)}>
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 8h14l-3.5-3.5M19 16H5l3.5 3.5" /></svg>
        </button>
        <button
          type="button"
          aria-label={$t("split.orientation")}
          title={$t("split.orientation")}
          aria-pressed={orientationOverride !== null}
          onclick={() => (orientationOverride = toggleOrientation(orientationOverride, width, height))}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <rect x="4" y="5" width="16" height="14" rx="2" />
            <!-- Shows the layout a press switches to. -->
            <path d={orientation === "row" ? "M4 12h16" : "M12 5v14"} />
          </svg>
        </button>
      </div>
    </div>

    <section
      class="pane"
      class:active={active === 1}
      class:lead={swapped}
      class:trail={!swapped}
      class:reference={pdf}
      class:collapsed={shown === 0}
      style:order={swapped ? 0 : 2}
      style:flex-grow={shown === null ? sideShare(1) : 1}
      aria-label={$t("split.second")}
      onpointerdowncapture={(event) => activateFromPointer(1, event)}
      onfocusin={() => activateFromFocus(1)}
    >
      {@render header(1)}
      <div class="pane-body" inert={choosing === 1}>{@render secondary()}</div>
    {#if choosing === 1 && picker}<div class="picker-body">{@render picker()}</div>{/if}
    </section>
  {/if}
</div>

<style>
  .split-layout {
    display: flex;
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }
  .split-layout.column { flex-direction: column; }
  .split-layout.dragging { cursor: col-resize; user-select: none; }
  .split-layout.column.dragging { cursor: row-resize; }

  .pane {
    position: relative;
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }
  .picker-title { color: var(--text); flex: 1; padding-inline: 8px; font-size: var(--text-md); }
  .pane-body[inert] { position: absolute; inset: 0; visibility: hidden; }
  .picker-body, .pane-body { position: relative; flex: 1 1 0; min-width: 0; min-height: 0; overflow: hidden; }
  /* Hidden, not removed: a maximized neighbour keeps its view, drafts and scroll position. */
  .collapsed { display: none; }

  .pane-header {
    display: flex;
    flex: none;
    align-items: center;
    gap: 4px;
    height: var(--control);
    padding: 0 4px 0 8px;
    border-bottom: 1px solid var(--edge-soft);
    background: var(--panel);
  }
  /* State is a tint: the active view's mark and title light up, nothing resizes. */
  .focus-mark {
    width: 6px;
    height: 6px;
    flex: none;
    border-radius: var(--radius-pill);
    background: var(--edge);
  }
  .pane.active .pane-header { border-bottom-color: var(--blueprint-light); }
  .pane.active .focus-mark { background: var(--blueprint-light); }

  button {
    display: grid;
    border: 0;
    padding: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    place-items: center;
  }
  button:hover { background: var(--wash); color: var(--text); }
  button:focus-visible, .divider-bar:focus-visible { outline: 2px solid var(--blueprint-light); outline-offset: 2px; }
  button[aria-pressed="true"] { color: var(--blueprint-light); }
  svg {
    width: var(--icon-dense);
    height: var(--icon-dense);
    fill: none;
    stroke: currentColor;
    stroke-width: var(--stroke-dense);
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .pane-title {
    display: flex;
    min-width: 0;
    max-width: 40%;
    height: var(--control-dense);
    gap: 4px;
    padding: 0 6px;
    font-size: var(--text-md);
  }
  .pane.active .pane-title { color: var(--text); font-weight: 600; }
  .title-text { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pane-actions { display: flex; gap: 2px; margin-left: auto; }
  .pane-actions button { width: var(--control-dense); height: var(--control-dense); }

  .divider { position: relative; z-index: 2; flex: none; order: 1; width: 1px; background: var(--edge); }
  .column > .divider { width: auto; height: 1px; }
  .divider.collapsed { display: none; }
  /* A wide invisible grip around the 1px line; touch-action keeps a finger drag off the scroller. */
  .divider-bar { position: absolute; inset: 0 -5px; cursor: col-resize; touch-action: none; }
  .column .divider-bar { inset: -5px 0; cursor: row-resize; }
  .divider-bar:hover, .dragging .divider-bar { background: var(--wash); }

  /* Sits in the header band, so it never covers a page. */
  .divider-tools {
    position: absolute;
    top: calc((var(--control) - var(--control-dense)) / 2 - 2px);
    left: 50%;
    display: flex;
    gap: 2px;
    padding: 2px;
    border: 1px solid var(--edge);
    border-radius: var(--radius-lg);
    background: var(--panel);
    transform: translateX(-50%);
  }
  /* Stacked: it sits in the lower header, between the title and that view's own actions. */
  .column .divider-tools { left: auto; right: 72px; transform: none; }
  /* Side by side: both headers leave room for the half of the tools that overlaps them. */
  .split-layout:not(.column) .pane.lead .pane-header { padding-right: 38px; }
  .split-layout:not(.column) .pane.trail .pane-header { padding-left: 40px; }
  .divider-tools button { width: var(--control-dense); height: var(--control-dense); }
</style>
