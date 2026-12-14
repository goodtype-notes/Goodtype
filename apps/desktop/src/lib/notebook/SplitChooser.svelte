<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../i18n";
  import { libraryRoot, openLibraryNotebook } from "../ipc/library";
  import { listRecentNotebooks } from "../ipc/workspace";
  import { listPdfBackgroundPages } from "../ipc/notebook";
  import type { NotebookTab } from "./tabs";
  import LibrarySurface from "../library/LibrarySurface.svelte";
  import type { ShelfLocation } from "../library/location";
  import type { UiText } from "../i18n";
  import { pdfChoices, relativeNotebook, type SplitTarget } from "./splitView";

  let { root, tabs, pages, current, onChoose, location, coverRevision, onStatus, pdfAllowed, materials }: {
    root: string; tabs: NotebookTab[]; pages: {id:string}[]; current:string;
    onChoose:(target:SplitTarget)=>Promise<boolean>; location: ShelfLocation; coverRevision: number; onStatus: (message: UiText) => void;
    pdfAllowed:boolean; materials:{sourcePath:string;page:number}[];
  } = $props();
  const desktop = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
  let section = $state<"library" | "pages" | "books">(desktop ? "library" : "pages");
  let panel: HTMLElement;
  let disposed = false;
  let recent = $state<{title:string;path:string}[]>([]);
  let pdfs = $state.raw(new Map<string, number>());
  let busy = $state(false);
  let failed = $state(false);
  let number = $state(1);
  const label = (n:number) => $t("workspace.page", {value2:n});
  onMount(() => {
    panel.focus({preventScroll:true});
    number = Math.max(1,pages.findIndex(p=>p.id===current)+1);
    const addFiles = (files: Map<string,number>) => {
      for (const item of materials) files.set(item.sourcePath,item.page+1);
      pdfs = files;
    };
    addFiles(new Map());
    if (!desktop) return;
    if (pdfAllowed) void listPdfBackgroundPages(root).then(rows=>addFiles(pdfChoices(rows,current))).catch(()=>failed=true);
    void Promise.all([libraryRoot(), listRecentNotebooks()]).then(([lib,rows])=>{
      if (lib) recent = rows.flatMap(r=>{
        const path=relativeNotebook(lib,r.root);
        return path && !tabs.some(tab=>tab.root===r.root) ? [{title:r.title,path}] : [];
      }).slice(0,5);
    }).catch(()=>{});
    return () => { disposed = true; };
  });

  async function run(action:()=>Promise<boolean>) {
    if (busy) return;
    busy=true;
    try { failed = !await action(); } catch { failed=true; }
    finally { busy=false; }
  }
  function libraryBook(path:string) {
    void run(async()=>{
      const root = await openLibraryNotebook(path);
      return !disposed && onChoose({kind:"book",root});
    });
  }
  function page(id:string) {
    void run(()=>onChoose({kind:"page",root,id}));
  }
</script>

<section bind:this={panel} tabindex="-1" class="picker" aria-label={$t("split.open")} aria-busy={busy} inert={busy}>
  {#if failed}<p role="alert">{$t("split.failed")}</p>{/if}
  {#snippet shortcuts()}
    <button aria-pressed={section==="pages"} onclick={()=>section="pages"}>{pdfAllowed ? $t("split.pagesPdf") : $t("split.pages")}</button>
    <button aria-pressed={section==="books"} onclick={()=>section="books"}>{$t("split.openRecent")}</button>
  {/snippet}
  {#snippet choices()}
    <div class="choices">
      {#if section==="pages"}
        <h3>{$t("split.thisBook")}</h3>
        <button onclick={()=>page(current)}>{$t("split.same")}<span>{label(pages.findIndex(p=>p.id===current)+1)}</span></button>
        {#if pages.length>1}
          <form onsubmit={e=>{e.preventDefault();if(pages[number-1]) page(pages[number-1].id)}}>
            <input aria-label={$t("split.pages")} type="number" min="1" max={pages.length} bind:value={number} required/>
            <button type="submit">{$t("split.beside",{number:number || 1})}<span>↗</span></button>
          </form>
          <div class="numbers">
            {#each pages as item,i}
              <button class:current={current===item.id} aria-label={label(i+1)} onclick={()=>page(item.id)}>{i+1}</button>
            {/each}
          </div>
        {/if}
        {#if pdfAllowed}
          <h3>{$t("split.pdf")}</h3>
          {#each [...pdfs] as [sourcePath,initialPage]}
            <button onclick={()=>run(()=>onChoose({kind:"pdf",root,sourcePath,initialPage}))}>{sourcePath.split("/").at(-1)}<span>{label(initialPage)}</span></button>
          {:else}<p>{$t("split.empty")}</p>{/each}
        {/if}
      {:else}
        <h3>{$t("split.otherBooks")}</h3>
        {#each tabs as tab}
          <button onclick={()=>run(()=>onChoose({kind:"book",root:tab.root}))}>{tab.title}<span>↗</span></button>
        {/each}
        {#if recent.length}
          <h3>{$t("split.recent")}</h3>
          {#each recent as item}
            <button onclick={()=>libraryBook(item.path)}>{item.title}<span>↗</span></button>
          {/each}
        {/if}
      {/if}
    </div>
  {/snippet}
  <LibrarySurface tauriAvailable={desktop} {location} {coverRevision} {onStatus}
    picker={{tabs: shortcuts, content: section==="library" ? undefined : choices, showShelf:()=>section="library"}}
    onOpen={root=>void run(()=>onChoose({kind:"book",root}))}/>
</section>

<style>
  .picker { display:flex; flex-direction:column; height:100%; background:var(--surround); color:var(--text); font:var(--text-md) var(--font-ui); }
  .choices { flex:1; min-height:0; overflow:auto; padding: 0 16px 96px; }
  button[aria-pressed] { width:auto; white-space:nowrap; color:var(--muted); min-height:var(--control); padding:0 10px; }
  button[aria-pressed=true] { background:var(--accent-fill); color:var(--text); font-weight:600; }
  form,button{display:flex;align-items:center;justify-content:space-between;gap:8px}
  h3,p{font-size:13px;margin:12px 8px 4px;color:var(--muted);overflow-wrap:anywhere}
  h3{padding-top:10px;border-top:1px solid var(--edge-soft)}
  button,input{color:inherit;background:transparent;font:inherit;border:0;border-radius:7px;min-height:38px;padding:6px 9px}
  button{width:100%;text-align:left;overflow-wrap:anywhere;cursor:pointer}
  button:hover,.current{background:var(--wash);color:var(--blueprint-light)}
  button:focus-visible,input:focus-visible{outline:2px solid var(--blueprint);outline-offset:-2px}

  span{white-space:nowrap;color:var(--muted)}
  input{width:76px;border:1px solid var(--edge-soft)}
  .numbers{display:grid;grid-template-columns:repeat(auto-fill,minmax(45px,1fr));max-height:124px;overflow:auto;margin-top:6px}
  .numbers button{justify-content:center}
</style>
