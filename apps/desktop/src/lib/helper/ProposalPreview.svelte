<script lang="ts">
  import { pageToViewport } from "../geometry/coordinates";
  import { proposalPreview, proposalPreviewActions } from "./state";
  import { t } from "../i18n";

  let { root, pageId, width, height, zoom }: {
    root: string; pageId: string; width: number; height: number; zoom: number;
  } = $props();
  const view = $derived({ pageOriginX: 0, pageOriginY: 0, zoom });
  const size = $derived(pageToViewport({ x: width, y: height }, view));
  const shown = $derived($proposalPreview?.root === root && $proposalPreview.pageId === pageId && $proposalPreview.kind !== "preset_install" && !$proposalPreview.edit ? $proposalPreview : null);
  /// The action bar sits under the lowest previewed block, kept inside the page.
  const bar = $derived.by(() => {
    if (!shown?.items.length) return null;
    const left = Math.min(...shown.items.map(item => item.object.x));
    const bottom = Math.max(...shown.items.map(item => item.object.y + item.heightPt));
    const at = pageToViewport({ x: left, y: bottom }, view);
    return { x: Math.max(0, Math.min(at.x, size.x - 260)), y: Math.min(at.y + 6, size.y - 40) };
  });
</script>

{#if shown}
  <svg class="preview" viewBox={`0 0 ${size.x} ${size.y}`} aria-hidden="true" style="pointer-events: none">
    {#each shown.items as item (item.object.id)}
      {@const position = pageToViewport(item.object, view)}
      {@const bounds = pageToViewport({ x: item.widthPt, y: item.heightPt }, view)}
      <rect x={position.x} y={position.y} width={bounds.x} height={bounds.y} fill="white" />
      <image x={position.x} y={position.y} width={bounds.x} height={bounds.y}
        href={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(item.svg)}`} />
      <rect class="outline" x={position.x - 2} y={position.y - 2} width={bounds.x + 4} height={bounds.y + 4} />
    {/each}
  </svg>
  {#if bar && $proposalPreviewActions}
    {@const actions = $proposalPreviewActions}
    <div class="bar" role="group" aria-label={$t("proposal.review")} style:left={`${bar.x}px`} style:top={`${bar.y}px`} data-preserve-selection>
      {#if actions.apply}<button type="button" class="primary" disabled={actions.busy} onclick={actions.apply}>{$t("proposal.applyShort")}</button>{/if}
      <button type="button" disabled={actions.busy} onclick={actions.review}>{$t("proposal.reviewShort")}</button>
      <button type="button" disabled={actions.busy} onclick={actions.dismiss}>{$t("proposal.dismiss")}</button>
    </div>
  {/if}
{/if}

<style>
  .preview {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
    z-index: 24;
  }
  .outline { fill: none; stroke: var(--blueprint-light); stroke-width: 1.5; stroke-dasharray: 5 4; }
  .bar { position: absolute; z-index: 26; display: flex; gap: 4px; padding: 4px; border: 1px solid var(--edge); border-radius: var(--radius); background: var(--panel); box-shadow: var(--shadow-panel); }
  button { min-height: var(--control-dense); padding: 0 10px; border: 1px solid transparent; border-radius: var(--radius); background: transparent; color: var(--text); font: inherit; font-size: var(--text-sm); cursor: pointer; }
  button:hover:not(:disabled) { background: var(--wash); }
  button:disabled { opacity: var(--disabled); cursor: default; }
  button:focus-visible { outline: 2px solid var(--blueprint-light); outline-offset: 2px; }
  .primary { background: var(--blueprint); color: var(--on-accent); font-weight: 600; }
  .primary:hover:not(:disabled) { background: var(--blueprint-hover); }
  @media (pointer: coarse) { button { min-height: var(--control-touch); } }
</style>
