<script lang="ts">
  import { t } from "../i18n";
  import { pdfPrompt } from "../pdf/password.svelte";
  import Dialog from "./Dialog.svelte";

  let password = $state("");
  let field = $state<HTMLInputElement>();

  // Every question starts empty, including the one after a wrong password.
  $effect(() => {
    if (!pdfPrompt.current) return;
    password = "";
    field?.focus();
  });

  const cancel = () => pdfPrompt.current?.answer(null);
  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (password) pdfPrompt.current?.answer(password);
  }
</script>

{#if pdfPrompt.current}
  <Dialog title={$t("pdfPassword.title")} lead={$t("pdfPassword.lead")} size="sm" onClose={cancel}>
    <form onsubmit={submit}>
      <label>
        <span>{$t("pdfPassword.password")}</span>
        <input bind:this={field} bind:value={password} type="password" autocomplete="off" />
      </label>
      {#if pdfPrompt.current.wrong}<p class="problem" role="alert">{$t("pdfPassword.wrong")}</p>{/if}
      <p class="hint">{$t("pdfPassword.copy")}</p>
      <div class="actions">
        <button type="button" class="control" onclick={cancel}>{$t("library.cancel")}</button>
        <button type="submit" class="primary" disabled={!password}>{$t("pdfPassword.unlock")}</button>
      </div>
    </form>
  </Dialog>
{/if}

<style>
  form, label { display: grid; gap: 10px; }
  label { gap: 6px; }
  input { box-sizing: border-box; width: 100%; min-height: var(--control); padding: 0 10px; border: 1px solid var(--edge); border-radius: var(--radius); background: var(--wash); color: var(--text); font: inherit; }
</style>
