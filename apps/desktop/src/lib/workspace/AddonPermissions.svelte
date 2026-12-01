<script lang="ts">
  import { t } from "../i18n";
  import type { AddonPermission } from "../ipc/addons";

  let { folder = null, permissions, update = false, approval = false, install = false }: { folder?: string | null; permissions: AddonPermission[]; update?: boolean; approval?: boolean; install?: boolean } = $props();
</script>

  <p class="label">{$t(approval ? "addons.manager.approvalPermissions" : update ? "addons.manager.updatePermissions" : install ? "addons.store.installPermissions" : "addons.manager.permissions")}</p>
  {#if permissions.length}
    <ul>
      {#each permissions as permission (permission)}
        <li>{permission === "handoff-folder" && folder ? $t("handoff.permission",{folder}) : $t(`addons.manager.permission.${permission}`)}</li>
      {/each}
    </ul>
  {:else}
    <p class="hint">{$t("addons.manager.noPermissions")}</p>
  {/if}

<style>
  /* No box of its own: the parent decides the layout, this only carries the solid tokens. */
  .label { margin: 0; color: var(--text); font-size: var(--text-md); font-weight: 600; line-height: 1.4; }
  ul { margin: 4px 0 8px; padding-inline-start: 20px; color: var(--text); font-size: var(--text-md); line-height: 1.5; }
  .hint { margin: 0; color: var(--muted); font-size: var(--text-sm); line-height: 1.4; }
</style>
