<script lang="ts">
  import type { PageBackground } from "../model";
  import PdfBackground from "../pdf/PdfBackground.svelte";
  import { searchHighlights } from "../pdf/highlights.svelte";
  import { inkPageKey, pdfPageKey } from "../pdf/search";
  import { templateSvg } from "./template";

  /**
   * The paper a page is drawn on, under everything else.
   *
   * Rendered as one SVG rather than a repeating CSS background so it lines up with the exported
   * PDF: both sides resolve the same definition through the same rules, and a CSS pattern would
   * have its own opinion about where the first line goes.
   */
  let {
    background,
    widthPt,
    heightPt,
    root = null,
    pageId = null,
    zoom = 1,
  }: {
    background: PageBackground;
    widthPt: number;
    heightPt: number;
    root?: string | null;
    /** Set where recognized handwriting on this page can be highlighted by search. */
    pageId?: string | null;
    zoom?: number;
  } = $props();

  // Recomputed only when the paper or the page size changes, not on every zoom step: the SVG is
  // in page coordinates and the frame scales it.
  const markup = $derived(
    background.kind === "template"
      ? templateSvg(background.template, { widthPt, heightPt })
      : null,
  );

  const flat = $derived(
    background.kind === "plain" ? background.color : background.kind === "pdf" ? "#ffffff" : null,
  );

  const matches = $derived.by(() => {
    if (!root || searchHighlights.matches.length === 0) return [];
    const keys = [
      background.kind === "pdf" ? pdfPageKey(root, background.sourcePath, background.page) : null,
      pageId ? inkPageKey(root, pageId) : null,
    ];
    return searchHighlights.matches.filter((match) => keys.includes(match.key));
  });
</script>

<div class="paper-layer" style:background={flat ?? undefined}>
  {#if markup}
    <!-- Built from the page's own definition by `templateSvg`, never read from a file. -->
    {@html markup}
  {:else if background.kind === "pdf" && root}
    <PdfBackground
      {root}
      sourcePath={background.sourcePath}
      page={background.page}
      {widthPt}
      {zoom}
    />
  {/if}
  {#each matches as match (match.id)}
    {#each match.boxes as box}
      <div
        class="search-mark"
        class:active={match.id === searchHighlights.activeId}
        data-search-active={match.id === searchHighlights.activeId || undefined}
        style:left="{box.x * 100}%"
        style:top="{box.y * 100}%"
        style:width="{box.width * 100}%"
        style:height="{box.height * 100}%"
      ></div>
    {/each}
  {/each}
</div>

<style>
  .paper-layer {
    position: absolute;
    z-index: -2147483648;
    inset: 0;
    pointer-events: none;
  }

  /* Multiplied over the paper or PDF raster so text stays readable; ink and objects stay above. */
  .search-mark {
    position: absolute;
    border-radius: 2px;
    background: #ffe36e;
    mix-blend-mode: multiply;
  }
  .search-mark.active { background: #ffab40; outline: 2px solid #d9480f; }

  .paper-layer :global(svg) {
    display: block;
    width: 100%;
    height: 100%;
  }
</style>
