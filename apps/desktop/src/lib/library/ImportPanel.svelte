<script lang="ts">
  import AddonApproval from "../workspace/AddonApproval.svelte";
  import AddonPermissions from "../workspace/AddonPermissions.svelte";
  import { ADDON_AVAILABILITY_CHANGED } from "../ipc/addons";
  import { t } from "../i18n";
  import { onDestroy, onMount, tick } from "svelte";
  import Dialog from "../workspace/Dialog.svelte";
  import type { ImportAddon } from "../ipc/addons";
  import { errorDetails } from "../ipc/errors";
  import {
    allImporterStatus,
    artworkDetail,
    cancelImporter,
    checkImporterUpdate,
    dismissImporter,
    importerBusy,
    importerInstallReason,
    installImporter,
    megabytes,
    pickImportSource,
    startImport,
    summarize,
    updateImporter,
    type ImporterId,
    type ImporterStatus,
    type NotebookOutcome,
  } from "../ipc/importer";

  /**
   * Import notebooks in the same panel as a new notebook. The sources are
   * tabs on the title row; each importer keeps its own download, chosen file and job in Rust, so
   * switching tabs never disturbs the other. A conversion can run for minutes, so closing the
   * panel never stops it: the Library shows an "Import running" button that brings the panel
   * back. Nothing is downloaded until the download button is pressed.
   */
  let {
    tool = $bindable(),
    sources,
    folder,
    folderName,
    onClose,
    onShowFolder,
    onImported,
  }: {
    /** The source on show; the Library remembers it for the next time the panel opens. */
    tool: ImporterId;
    sources: ImportAddon[];
    /** The Library folder the import goes into (relative; empty is the Library root). */
    folder: string;
    folderName: string;
    onClose: () => void;
    onShowFolder: (path: string) => void;
    onImported: () => void;
  } = $props();

  let statuses = $state<Record<ImporterId, ImporterStatus> | null>(null);
  const availableSources = $derived(sources.filter(({ id }) => !statuses?.[id]?.disabled));
  const sourceIds = $derived(availableSources.map(({ id }) => id));
  const selectedSource = $derived(sources.find(({ id }) => id === tool) ?? sources[0]);
  const prefix = $derived(selectedSource.i18nPrefix);
  const source = $derived({
    name: $t(`${prefix}.label`),
    lead: $t(`${prefix}.description`),
    release: $t(`${prefix}.release`),
    fileHelp: $t(`${prefix}.fileHelp`),
    destinationHelp: $t(`${prefix}.destinationHelp`),
    artwork: selectedSource.artwork,
    limits: $t(`${prefix}.limits`),
    batch: $t(`${prefix}.batch`),
  });

  let failure = $state<string | null>(null);
  let allowArtwork = $state(false);
  let tabs = $state<Partial<Record<ImporterId, HTMLButtonElement>>>({});
  let timer: ReturnType<typeof setInterval> | undefined;
  /** Each source's finished result is announced to the Library once. */
  const announced = new Set<ImporterId>();

  const status = $derived(statuses?.[tool] ?? null);
  const activity = $derived(status?.activity ?? { kind: "idle" as const });
  const busy = $derived(importerBusy(activity));
  const checking = $derived(activity.kind === "checking");
  const downloadRelease = $derived(status?.update ?? status?.release);

  async function refresh() {
    try {
      statuses = await allImporterStatus();
      if (statuses[tool]?.disabled) {
        const first = sourceIds[0];
        if (!first) {
          onClose();
          return;
        }
        tool = first;
        allowArtwork = false;
        void tick().then(() => tabs[first]?.focus());
      }
      failure = null;
    } catch (error) {
      failure = errorDetails(error);
    }
    const running = statuses ? sourceIds.some((id) => importerBusy(statuses![id].activity)) : false;
    if (running && !timer) timer = setInterval(() => void refresh(), 400);
    if (!running && timer) {
      clearInterval(timer);
      timer = undefined;
    }
    for (const id of sourceIds) {
      const kind = statuses?.[id].activity.kind;
      if (kind === "finished" && !announced.has(id)) {
        announced.add(id);
        onImported();
      } else if (kind !== "finished") {
        announced.delete(id);
      }
    }
  }

  onMount(() => {
    void refresh();
    void tick().then(() => tabs[tool]?.focus());
    window.addEventListener(ADDON_AVAILABILITY_CHANGED, refresh);
    return () => window.removeEventListener(ADDON_AVAILABILITY_CHANGED, refresh);
  });

  onDestroy(() => {
    if (timer) clearInterval(timer);
  });

  async function act(action: () => Promise<unknown>) {
    failure = null;
    let actionProblem: string | null = null;
    try {
      await action();
    } catch (error) {
      actionProblem = errorDetails(error);
    }
    await refresh();
    if (actionProblem) failure = actionProblem;
  }

  const download = () => act(() => (status?.update ? updateImporter(tool) : installImporter(tool)));
  async function checkUpdate() {
    failure = null;
    await checkImporterUpdate(tool).catch(() => {});
    await refresh();
  }
  const update = () => act(() => updateImporter(tool));
  const cancel = () => act(() => cancelImporter(tool));
  const pick = () => act(() => pickImportSource(tool));
  const begin = (into: string | null = null, artwork = allowArtwork) => {
    announced.delete(tool);
    return act(() => startImport(tool, folder, artwork, into));
  };
  async function finish() {
    await act(() => dismissImporter(tool));
    onClose();
  }
  /** Back to the form after a result, keeping the chosen file. */
  const again = () => act(() => dismissImporter(tool));

  function choose(id: ImporterId) {
    if (id === tool) return;
    tool = id;
    failure = null;
    allowArtwork = false;
    void refresh();
  }

  /** Arrow keys move between the sources, as in any tab list. */
  function tabKey(event: KeyboardEvent) {
    const step = event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0;
    const target =
      event.key === "Home"
        ? sourceIds[0]
        : event.key === "End"
          ? sourceIds[sourceIds.length - 1]
          : step
            ? sourceIds[(sourceIds.indexOf(tool) + step + sourceIds.length) % sourceIds.length]
            : null;
    if (!target) return;
    event.preventDefault();
    choose(target);
    void tick().then(() => tabs[target]?.focus());
  }

  /** Closing hides the panel; a running job carries on and the Library keeps showing it. */
  function close() {
    if (busy || activity.kind === "finished" || activity.kind === "importFailed") onClose();
    else void finish();
  }

  const today = new Date().toISOString().slice(0, 10);

  const outcomeLabel: Record<NotebookOutcome["status"], string> = $derived({
    imported: $t("library.imported"),
    alreadyThere: $t("library.alreadyImported"),
    needsArtwork: $t("library.needsVectorArtwork"),
    failed: $t("library.failed"),
    cancelled: $t("library.cancelled"),
  });

  function pagesLabel(count: number) {
    return $t("counts.pages", { count });
  }

  /** One line under a notebook's name: what happened, in this panel's words. */
  function detail(notebook: NotebookOutcome): string {
    const parts = [outcomeLabel[notebook.status]];
    if (notebook.status === "imported") {
      parts.push(pagesLabel(notebook.pages));
      if (notebook.artworkPages) parts.push($t("library.withVectorArtwork", { "value1": pagesLabel(notebook.artworkPages) }));
    }
    if (notebook.status === "needsArtwork" && notebook.error) {
      // The importer names the first page that needs it and why.
      parts.push(artworkDetail(notebook.error, $t));
    }
    return parts.join(" · ");
  }

  function resultSentence(result: Extract<typeof activity, { kind: "finished" }>["result"]) {
    const counts = summarize(result);
    const parts: string[] = [];
    if (counts.imported) parts.push($t("library.imported2", { "imported": counts.imported, "value2": $t("counts.notebook", { count: counts.imported }).replace(/^\S+\s+/, "") }));
    if (counts.alreadyThere) parts.push($t("library.alreadyImported2", { "alreadyThere": counts.alreadyThere }));
    if (counts.needsArtwork) parts.push($t("library.needVectorArtwork", { "needsArtwork": counts.needsArtwork }));
    if (counts.failed) parts.push($t("library.failed2", { "failed": counts.failed }));
    if (counts.cancelled) parts.push($t("library.cancelled2", { "cancelled": counts.cancelled }));
    if (!parts.length) return result.cancelled ? $t("library.importCancelledNothingWasImported") : $t("library.nothingWasImported");
    return `${parts.join(", ")}.`;
  }
</script>

<Dialog title={$t("library.importNotebooks")} size="lg" onClose={close} closeButton
  closeTitle={busy ? $t("library.closeTheImportKeepsRunning") : $t("library.close")}>
  {#snippet heading()}
      <!-- The sources are the title: choosing where notebooks come from is the panel's first step. -->
      <div class="sources" role="tablist" aria-label={$t("library.importFrom")}>
        {#each availableSources as { id, i18nPrefix } (id)}
          {@const running = statuses ? importerBusy(statuses[id].activity) : false}
          <button
            type="button"
            role="tab"
            id={`import-tab-${id}`}
            aria-selected={id === tool}
            aria-controls="import-source-panel"
            tabindex={id === tool ? 0 : -1}
            class:on={id === tool}
            bind:this={tabs[id]}
            onclick={() => choose(id)}
            onkeydown={tabKey}
          >
            {$t(`${i18nPrefix}.label`)}
            {#if running && id !== tool}<span class="running" title={$t("library.importRunning2")}><span class="sr">{$t("library.importRunning")}</span></span>{/if}
          </button>
        {/each}
      </div>
      <p class="lead">
        {source.lead}
        {#if status?.installed && (!busy || checking)}<span class="version">{$t("library.importerAvailableOffline", { "installed": status.installed })}</span>{/if}
      </p>
  {/snippet}
  {#snippet children()}
  <div class="body" id="import-source-panel" role="tabpanel" aria-labelledby={`import-tab-${tool}`} aria-live="polite">
    {#if !status}
      <p class="lead">{$t("library.readingImporterStatus")}</p>
    {:else if !status.platformSupported}
      <p class="lead">{$t("library.theImporterIsCurrentlyAvailableForWindows", { "name": source.name })}</p>
    {:else if activity.kind === "downloading"}
      <p class="status">{$t("library.downloadingTheImporterFromGitHub")}</p>
      <div class="progress" role="progressbar" aria-label={$t("library.download")} aria-valuemin="0" aria-valuemax={activity.total} aria-valuenow={activity.received}>
        <span style:transform={`scaleX(${activity.received / Math.max(activity.total, 1)})`}></span>
      </div>
      <div class="row">
        <span class="figure">{$t("library.of", { "value1": megabytes(activity.received), "value3": megabytes(activity.total) })}</span>
        <div class="spacer"></div>
        <button type="button" class="control" onclick={cancel}>{$t("library.cancel")}</button>
      </div>
    {:else if activity.kind === "awaitingApproval"}
      {#key activity.approval.token}
        <AddonApproval id={tool} approval={activity.approval} {refresh} />
      {/key}
    {:else if activity.kind === "installing"}
      <p class="status">{$t("library.verifyingAndInstallingThePackage")}</p>
      <div class="progress indeterminate" role="progressbar" aria-label={$t("library.installation")}><span></span></div>
    {:else if activity.kind === "importing" || activity.kind === "publishing"}
      <p class="status">
        {#if activity.kind === "publishing"}
          {$t("library.checkingNotebooksAndAddingThemToThe")}
        {:else if activity.cancelling}
          {$t("library.cancellingCompletedNotebooksWillBeKept")}
        {:else if activity.total > 0}
          {$t("library.convertingNotebookOf", { "value2": Math.min(activity.done + 1, activity.total), "total": activity.total })}
        {:else}
          {$t("library.readingTheFile")}
        {/if}
      </p>
      {#if activity.kind === "importing" && activity.total > 0}
        <div class="progress" role="progressbar" aria-label={$t("library.import")} aria-valuemin="0" aria-valuemax={activity.total} aria-valuenow={activity.done}>
          <span style:transform={`scaleX(${activity.done / activity.total})`}></span>
        </div>
      {:else}
        <div class="progress indeterminate" role="progressbar" aria-label={$t("library.import")}><span></span></div>
      {/if}
      <div class="row">
        <span class="hint">{$t("library.youCanKeepWorkingInGoodtypeWhile")}</span>
        <div class="spacer"></div>
        {#if activity.kind === "importing"}
          <button type="button" class="control" disabled={activity.cancelling} onclick={cancel}>{$t("library.cancel")}</button>
        {/if}
      </div>
    {:else if activity.kind === "finished"}
      {@const result = activity.result}
      {@const counts = summarize(result)}
      <p class="status">{resultSentence(result)}</p>
      {#if result.problem}<p class="problem" role="alert">{result.problem}</p>{/if}
      {#if result.notebooks.length}
        <ul class="outcomes">
          {#each result.notebooks as notebook (notebook.source)}
            <li class={notebook.status}>
              <svg viewBox="0 0 24 24" aria-hidden="true">
                {#if notebook.status === "imported" || notebook.status === "alreadyThere"}
                  <path d="m5 12.5 4.5 4.5L19 7.5" />
                {:else if notebook.status === "cancelled"}
                  <path d="M7 12h10" />
                {:else}
                  <circle cx="12" cy="12" r="8" />
                  <path d="M12 8v4.5M12 15.8v.2" />
                {/if}
              </svg>
              <div class="outcome">
                <span class="name">{notebook.source}</span>
                <span class="detail">{detail(notebook)}</span>
                {#if notebook.error && notebook.status !== "needsArtwork"}<span class="error">{notebook.error}</span>{/if}
                {#if notebook.warnings.length}
                  <details>
                    <summary>{$t("counts.notes", { count: notebook.warnings.length })}</summary>
                    <ul>{#each notebook.warnings as warning}<li>{warning}</li>{/each}</ul>
                  </details>
                {/if}
              </div>
            </li>
          {/each}
        </ul>
      {/if}
      {#if counts.needsArtwork}
        <p class="note">
          {$t("library.someContentNeedsVectorArtworkIncludingOutline")}
        </p>
      {/if}
      <div class="actions">
        {#if counts.needsArtwork && status.source}
          <button type="button" class="control" onclick={() => void begin(result.batch, true)}>
            {$t("library.importRemainingNotebooksWithArtwork")}
          </button>
        {/if}
        <button type="button" class="control" onclick={again}>{$t("library.importAnotherFile")}</button>
        <div class="spacer"></div>
        {#if result.batch}
          <button type="button" class="control" onclick={() => { const batch = result.batch; void finish().then(() => batch && onShowFolder(batch)); }}>{$t("library.openFolder")}</button>
        {/if}
        <button type="button" class="primary" onclick={() => void finish()}>{$t("library.done")}</button>
      </div>
    {:else if activity.kind === "importFailed"}
      <p class="status">{$t("library.theImportCouldNotBeCompleted")}</p>
      <p class="problem" role="alert">{activity.message}</p>
      <p class="hint">{$t("library.yourFileIsUnchangedNoIncompleteNotebooks", { "name": source.name })}</p>
      <div class="actions">
        <div class="spacer"></div>
        <button type="button" class="control" onclick={again}>{$t("library.back")}</button>
        <button type="button" class="primary" onclick={() => void begin()}>{$t("library.tryAgain")}</button>
      </div>
    {:else if !status.installed}
      <p class="lead">
        {$t("library.filesAreConvertedByAnOptionalImporter", { "name": source.name })}
      </p>
      <dl class="facts">
        <dt>{$t("library.source")}</dt>
        <dd>
          {$t("library.githubRelease", { "release": source.release })}{#if downloadRelease}{$t("library.version", { "version": downloadRelease.version, "value4": megabytes(downloadRelease.sizeBytes) })}{/if}
        </dd>
        <dt>{$t("library.whatIsSent")}</dt>
        <dd>{$t("library.onlyTheDownloadRequestYourNotesStay")}</dd>
        <dt>{$t("library.afterDownload")}</dt>
        <dd>{$t("library.importWorksOfflineImportedNotebooksDoNot")}</dd>
      </dl>
      {#if downloadRelease}
        <AddonPermissions permissions={status.catalogPermissions} />
      {/if}
      {#if status.needsReinstall}
        <p class="problem" role="alert">{$t("addons.manager.status.needs-reinstall")}</p>
      {:else if status.installedProblem}
        <p class="problem" role="alert">{$t("library.theInstalledImporterCannotBeUsed", { "installedProblem": status.installedProblem })}</p>
      {/if}
      {#if activity.kind === "installFailed"}
        <p class="problem" role="alert">
          {$t("addons.manager.activity.installFailed")} {importerInstallReason(activity.problem, $t)} {activity.message}
        </p>
      {/if}
      <div class="actions">
        <button type="button" class="control" onclick={close}>{$t("library.cancel")}</button>
        {#if downloadRelease}
          <button type="button" class="primary" disabled={checking} onclick={download}>
            {activity.kind === "installFailed" ? $t("library.retryInstallation") : $t("library.downloadImporter", { "value1": megabytes(downloadRelease.sizeBytes) })}
          </button>
        {:else}
          <p class="hint">{$t(status.needsReinstall ? "addons.manager.noCompatibleRelease" : "library.noVerifiedImporterReleaseIsAvailableFor")}</p>
        {/if}
        {#if !status.update}
          <button type="button" class="control" disabled={checking} onclick={checkUpdate}>{checking ? $t("library.checking") : $t("library.checkForUpdates")}</button>
        {/if}
      </div>
      {#if status.updateProblem && !checking}
        <p class="problem" role="alert">{$t("library.updateCheckFailed", { "updateProblem": $t(`addons.manager.registryProblem.${status.updateProblem}`) })}</p>
      {:else if status.updateChecked && !status.update && !checking}
        <p class="hint" role="status">{$t("library.noNewerImporterVersionIsAvailable")}</p>
      {/if}
    {:else}
      <div class="updates">
        {#if status.update}
          <AddonPermissions permissions={status.catalogPermissions} update />
          <div class="row">
            <span class="hint">{$t("library.versionAvailable", { "version": status.update.version, "value4": megabytes(status.update.sizeBytes) })}</span>
            <button type="button" class="primary" disabled={checking} onclick={update}>{$t("library.update")}</button>
          </div>
        {:else}
          <div class="row">
            <span class="hint" role="status">
              {#if checking}
                {$t("library.checkingGitHubForANewerImporter")}
              {:else if status.updateChecked && !status.updateProblem}
                {$t("library.noUpdatesAvailableImporterIsUpTo", { "installed": status.installed })}
              {:else}
                {$t("library.newVersionsAreDownloadedFromGitHubOnly")}
              {/if}
            </span>
            <button type="button" class="control" disabled={checking} onclick={checkUpdate}>{checking ? $t("library.checking") : $t("library.checkForUpdates")}</button>
          </div>
        {/if}
        {#if status.updateProblem && !checking}
          <p class="problem" role="alert">{$t("library.updateCheckFailedYouCanKeepImporting", { "updateProblem": $t(`addons.manager.registryProblem.${status.updateProblem}`) })}</p>
        {/if}
        {#if activity.kind === "installFailed"}
          <p class="problem" role="alert">
            {$t("library.updateFailedThePreviousVersionIsStill", { "message": activity.message })} {importerInstallReason(activity.problem, $t)}
          </p>
        {/if}
      </div>
      <div class="form">
        <div class="field">
          <span class="label" id="import-source-label">{$t("library.file")}</span>
          <div class="pickrow">
            <button type="button" class="control" aria-describedby="import-source-help" onclick={pick}>
              {status.source ? $t("library.chooseAnotherFile") : $t("library.chooseFile")}
            </button>
            {#if status.source}
              <span class="chosen" aria-labelledby="import-source-label">{status.source.name} · {megabytes(status.source.sizeBytes)}</span>
            {/if}
          </div>
          <small id="import-source-help">{source.fileHelp}</small>
        </div>
        <div class="field">
          <span class="label">{$t("library.destination")}</span>
          <span class="destination">{$t("library.newFolderIn", { "batch": source.batch, "today": today, "folderName": folderName })}</span>
          <small>{source.destinationHelp}</small>
        </div>
        {#if source.artwork}
        <label class="check">
          <input type="checkbox" bind:checked={allowArtwork} />
          <span>
            <span class="label">{$t("library.keepUnsupportedContentAsVectorArtwork")}</span>
            <small>
              {$t("library.outlineAndDashedStrokesUnsupportedShapesAnd")}
            </small>
          </span>
        </label>
        {/if}
      </div>
      <div class="actions">
        <span class="hint">{source.limits}</span>
        <div class="spacer"></div>
        <button type="button" class="control" onclick={close}>{$t("library.cancel")}</button>
        <button type="button" class="primary" disabled={!status.source || checking} onclick={() => void begin()}>{$t("library.import")}</button>
      </div>
    {/if}
    {#if failure}<p class="problem" role="alert">{$t("errors.operation", { details: failure })}</p>{/if}
  </div>
  {/snippet}
</Dialog>

<style>
  /* The new-notebook panel's frame, so both Library dialogs are one family. */

  /* The sources sit where the title was, at the title's size: the active one reads as the
     heading, the other as a quieter alternative one step away. */
  .sources {
    display: flex;
    gap: 20px;
    margin-bottom: 6px;
  }

  .sources button {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 2px 0 7px;
    border: 0;
    background: none;
    color: var(--muted);
    font: inherit;
    font-family: var(--font-display);
    font-size: var(--text-xl);
    font-weight: 600;
    cursor: pointer;
    transition: color var(--fast) ease-out;
  }

  .sources button::after {
    position: absolute;
    right: 0;
    bottom: 0;
    left: 0;
    height: 2px;
    border-radius: 1px;
    background: var(--blueprint);
    content: "";
    transform: scaleX(0);
    transition: transform var(--enter) ease-out;
  }

  .sources button:hover {
    color: var(--text);
  }

  .sources button.on {
    color: var(--text);
  }

  .sources button.on::after {
    transform: scaleX(1);
  }

  .sources button:focus-visible {
    outline: 2px solid var(--blueprint-light);
    outline-offset: 3px;
    border-radius: 2px;
  }

  /* A job still running on the other source: the same pulse as the Library's import button. */
  .running {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--blueprint);
    animation: running 1.2s ease-in-out infinite;
  }

  @keyframes running {
    50% {
      opacity: 0.35;
    }
  }

  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .outcome .error {
    color: var(--oxide-text);
  }

  .body {
    display: grid;
    gap: 14px;
  }

  small {
    color: var(--muted);
    font-size: var(--text-sm);
    line-height: 1.45;
  }

  .version {
    display: block;
    margin-top: 2px;
    color: var(--quiet);
    font-size: var(--text-sm);
  }

  .updates {
    display: grid;
    gap: 10px;
  }

  .updates .row {
    justify-content: space-between;
    flex-wrap: wrap;
  }

  /* What is happening now, or what happened: the line the eye should land on. */

  .note {
    color: var(--muted);
    font-size: var(--text-sm);
  }

  .row,
  .pickrow {
    display: flex;
    gap: 8px;
    align-items: center;
  }

  .body .actions {
    margin-top: 6px;
  }

  .figure {
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  /* Scaled, not resized: the bar updates while the writer may be drawing elsewhere, and a
     transform never makes the page lay out again. */

  .form {
    display: grid;
    gap: 14px;
  }

  .field {
    display: grid;
    gap: 5px;
  }

  .label {
    color: var(--text);
    font-weight: 600;
  }

  .chosen {
    color: var(--text);
    overflow-wrap: anywhere;
  }

  .destination {
    color: var(--text);
  }

  .check {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 10px;
    align-items: start;
    cursor: pointer;
  }

  .check > span {
    display: grid;
    gap: 3px;
  }

  .check input {
    width: 16px;
    height: 16px;
    margin: 2px 0 0;
    accent-color: var(--blueprint);
  }

  .outcomes {
    display: grid;
    gap: 2px;
    max-height: 300px;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  .outcomes > li {
    display: grid;
    grid-template-columns: 18px 1fr;
    gap: 10px;
    padding: 7px 0;
    border-top: 1px solid var(--edge-soft);
  }

  .outcomes > li:first-child {
    border-top: 0;
  }

  .outcomes svg {
    width: 18px;
    height: 18px;
    margin-top: 1px;
    fill: none;
    stroke: currentColor;
    stroke-linecap: round;
    stroke-linejoin: round;
    stroke-width: 2;
  }

  .imported svg,
  .alreadyThere svg {
    color: var(--sage-text);
  }

  .needsArtwork svg {
    color: var(--amber-text);
  }

  .failed svg {
    color: var(--oxide-text);
  }

  .cancelled svg {
    color: var(--quiet);
  }

  .outcome {
    display: grid;
    gap: 2px;
    min-width: 0;
  }

  .outcome .name {
    overflow-wrap: anywhere;
  }

  .outcome .detail {
    color: var(--muted);
    font-size: var(--text-sm);
  }

  details {
    color: var(--muted);
    font-size: var(--text-sm);
  }

  summary {
    width: max-content;
    cursor: pointer;
  }

  details ul {
    margin: 4px 0 0;
    padding-left: 16px;
  }

  button:focus-visible,
  input:focus-visible,
  summary:focus-visible {
    outline: 2px solid var(--blueprint-light);
    outline-offset: 2px;
  }

  @media (prefers-reduced-motion: reduce) {
    .running {
      animation: none;
    }

    .sources button,
    .sources button::after {
      transition: none;
    }
  }
</style>
