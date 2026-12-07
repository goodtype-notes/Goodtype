<script lang="ts">
  import { t } from "../i18n";
  import { errorDetails } from "../ipc/errors";
  import { searchNotebook } from "../ipc/notebook";
  import { searchHighlights } from "../pdf/highlights.svelte";
  import { MAX_PDF_MATCHES, searchPdfText, withInkHighlight } from "../pdf/search";
  import type { SearchHit } from "../settings";

  let {
    root,
    tauriAvailable,
    onNavigate,
    onClose,
  }: {
    root: string;
    tauriAvailable: boolean;
    onNavigate: (hit: SearchHit) => void;
    onClose: () => void;
  } = $props();

  let query = $state("");
  let hits = $state<SearchHit[]>([]);
  let searched = $state(false);
  let readingPdf = $state(false);
  let unreadablePdfPages = $state(0);
  let truncated = $state(false);
  let activeKey = $state("");
  let list = $state<HTMLOListElement>();
  let failure = $state("");
  let inputElement = $state<HTMLInputElement>();
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  let searchGeneration = 0;

  $effect(() => {
    inputElement?.focus();
    return () => {
      searchGeneration += 1;
      if (searchTimer) clearTimeout(searchTimer);
    };
  });

  const keyOf = (hit: SearchHit) => hit.pdf?.id ?? `${hit.pageId}:${hit.objectId}`;
  const activeIndex = $derived(hits.findIndex((hit) => keyOf(hit) === activeKey));

  // Every match is marked while the search is open; closing it clears them.
  $effect(() => {
    searchHighlights.matches = hits.flatMap((hit) => (hit.pdf ? [hit.pdf] : []));
    return () => {
      searchHighlights.matches = [];
      searchHighlights.activeId = "";
    };
  });

  $effect(() => {
    if (activeIndex >= 0) list?.querySelector("[aria-current]")?.scrollIntoView({ block: "nearest" });
  });

  function go(hit: SearchHit) {
    activeKey = keyOf(hit);
    searchHighlights.activeId = hit.pdf?.id ?? "";
    onNavigate(hit);
    inputElement?.focus({ preventScroll: true });
  }

  function step(direction: 1 | -1) {
    if (hits.length === 0) return;
    const from = activeIndex < 0 && direction < 0 ? 0 : activeIndex;
    go(hits[(from + direction + hits.length) % hits.length]);
  }

  function windowKeydown(event: KeyboardEvent) {
    if (!(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== "f") return;
    inputElement?.focus();
    inputElement?.select();
  }

  function scheduleSearch() {
    searchGeneration += 1;
    hits = [];
    searched = false;
    readingPdf = false;
    unreadablePdfPages = 0;
    truncated = false;
    activeKey = "";
    searchHighlights.activeId = "";
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(run, 200);
  }

  async function run() {
    const generation = ++searchGeneration;
    const requestedRoot = root;
    const trimmed = query.trim();
    const current = () => generation === searchGeneration && root === requestedRoot && query.trim() === trimmed;
    if (!trimmed || !tauriAvailable) {
      hits = [];
      searched = false;
      failure = "";
      return;
    }
    try {
      const result = await searchNotebook(requestedRoot, trimmed);
      if (!current()) return;
      hits = result.map((hit) => withInkHighlight(requestedRoot, hit));
      failure = "";
      const outcome = await searchPdfText(requestedRoot, trimmed, current, (found) => {
        // Typed hits are already listed; PDF hits slot in by page as they are found.
        hits = [...hits, ...found].sort((a, b) => a.pageNumber - b.pageNumber);
      }, (hasPdf) => (readingPdf = hasPdf));
      if (!current()) return;
      unreadablePdfPages = outcome.unreadable;
      truncated = outcome.truncated;
      readingPdf = false;
      searched = true;
    } catch (error) {
      if (!current()) return;
      readingPdf = false;
      failure = errorDetails(error);
    }
  }

  function keydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    } else if (event.key === "Enter" && hits.length > 0) {
      event.preventDefault();
      step(event.shiftKey ? -1 : 1);
    }
  }
</script>

<svelte:window onkeydown={windowKeydown} />

<!-- Notebook-scoped search of Typst sources, PDF background text and recognized handwriting. -->
<section class="search" role="search" aria-label={$t("workspace.searchTypedNotebookContent")}>
  <div class="field">
    <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="7"></circle><path d="m20 20-4-4"></path></svg>
    <input
      bind:this={inputElement}
      bind:value={query}
      type="search"
      placeholder={$t("workspace.searchTypedContent2")}
      aria-label={$t("workspace.searchTypedNotebookContent")}
      oninput={scheduleSearch}
      onkeydown={keydown}
    />
    {#if hits.length > 0}
      <span class="count" aria-live="polite">{activeIndex < 0 ? hits.length : `${activeIndex + 1} / ${hits.length}`}</span>
      <button type="button" aria-label={$t("workspace.searchPrevious")} title={$t("workspace.searchPrevious")} onclick={() => step(-1)}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="m6 15 6-6 6 6"></path></svg>
      </button>
      <button type="button" aria-label={$t("workspace.searchNext")} title={$t("workspace.searchNext")} onclick={() => step(1)}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="m6 9 6 6 6-6"></path></svg>
      </button>
    {/if}
    <button type="button" aria-label={$t("workspace.closeSearch")} onclick={onClose}>×</button>
  </div>
  {#if failure}
    <p class="state">{$t("errors.operation", { details: failure })}</p>
  {:else if searched && hits.length === 0}
    <p class="state">{$t("workspace.noTypedContentMatches")}</p>
  {/if}
  {#if hits.length > 0}
    <ol bind:this={list} aria-label={$t("workspace.searchResults")}>
      {#each hits as hit (keyOf(hit))}
        <li>
          <button type="button" aria-current={keyOf(hit) === activeKey || undefined} onclick={() => go(hit)}>
            <span class="page">{$t("workspace.p", { "pageNumber": hit.pageNumber })}</span>
            {#if hit.kind === "handwriting"}<span class="page">{$t("workspace.searchHandwritingHit")}</span>
            {:else if hit.pdf}<span class="page">{$t("workspace.searchPdfHit")}</span>{/if}
            <span class="excerpt">{hit.excerpt}</span>
          </button>
        </li>
      {/each}
    </ol>
  {/if}
  {#if readingPdf}
    <p class="state" role="status">{$t("workspace.searchingPdfText")}</p>
  {:else}
    {#if truncated}
      <p class="state">{$t("workspace.searchPdfTruncated", { count: MAX_PDF_MATCHES })}</p>
    {/if}
    {#if unreadablePdfPages > 0}
      <p class="state">{$t("workspace.unreadablePdfPages", { count: unreadablePdfPages })}</p>
    {/if}
  {/if}
</section>

<style>
  .search {
    position: absolute;
    top: 12px;
    right: 16px;
    z-index: 30;
    width: min(380px, calc(100% - 32px));
    border: 1px solid var(--edge);
    border-radius: var(--radius-lg);
    background: var(--panel);
    box-shadow: var(--shadow-menu);
  }

  .field { display: flex; align-items: center; gap: 8px; padding: 4px 4px 4px 12px; }

  .field > svg,
  .field button svg {
    width: var(--icon-dense);
    height: var(--icon-dense);
    flex: none;
    fill: none;
    stroke: var(--muted);
    stroke-linecap: round;
    stroke-width: var(--stroke-dense);
  }

  input {
    flex: 1;
    min-width: 0;
    height: var(--control);
    border: 0;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: var(--text-md);
    outline: none;
  }
  input::placeholder { color: var(--quiet); }

  .count { flex: none; color: var(--muted); font-size: var(--text-sm); font-variant-numeric: tabular-nums; }

  .field > button {
    display: grid;
    place-items: center;
    padding: 0;
    flex: none;
    width: var(--control-dense);
    height: var(--control-dense);
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--muted);
    font-size: var(--text-lg);
    line-height: 1;
    cursor: pointer;
  }
  .field > button:hover { background: var(--wash); color: var(--text); }
  .field > button:active { background: var(--wash-strong); }
  .field > button:focus-visible { outline: 2px solid var(--blueprint-light); outline-offset: 2px; }

  .state {
    margin: 0;
    padding: 12px;
    border-top: 1px solid var(--edge-soft);
    color: var(--muted);
    font-size: var(--text-md);
  }

  ol {
    max-height: 280px;
    overflow: auto;
    margin: 0;
    padding: 4px;
    border-top: 1px solid var(--edge-soft);
    list-style: none;
  }

  li button {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: var(--control);
    padding: 0 12px;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: var(--text-md);
    text-align: left;
    cursor: pointer;
  }
  li button:hover { background: var(--wash); }
  li button[aria-current] { background: var(--wash-strong); }
  li button:active { background: var(--wash-strong); }
  li button:focus-visible { outline: 2px solid var(--blueprint-light); outline-offset: -2px; }

  /* On a hovered row (--wash) --quiet fails contrast, so the page number is --muted. */
  .page { flex: none; color: var(--muted); font-size: var(--text-sm); font-variant-numeric: tabular-nums; }
  .excerpt { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

</style>
