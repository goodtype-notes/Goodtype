import { addonText, type ManagedAddon } from "../../ipc/addons";
import type { Translator } from "../../i18n";

export function addonStatusText(addon: Pick<ManagedAddon, "status" | "expectedApi" | "foundApi" | "missingFeatures">, t: Translator, detail = false): string {
  if (addon.status === "missing-features") {
    if (addon.missingFeatures === "handoff-route-conflict") {
      return t(detail ? "addons.manager.unavailable" : "handoff.routeConflict");
    }
    const feature = addon.missingFeatures || addon.foundApi;
    return feature ? t("addons.manager.status.missing-features", { feature }) : t("addons.store.installProblem.missingFeatures");
  }
  return t(`addons.manager.status.${addon.status}`, {
    expected: addon.expectedApi, found: addon.foundApi || t("addons.manager.unknownVersion"),
  });
}

export function matchesAddon(addon: Pick<ManagedAddon, "name">, query: string, language: string) {
  return addonText(addon.name, language).toLocaleLowerCase(language).includes(query.trim().toLocaleLowerCase(language));
}

export function addonAction(addon: ManagedAddon) {
  if (addon.activity === "downloading" || addon.activity === "installing") return "cancel";
  if (addon.approval || ["checking", "awaitingApproval", "importing", "publishing"].includes(addon.activity)) return null;
  if (addon.update) return "update";
  if (addon.release && addon.status === "needs-reinstall") return "reinstall";
  if (addon.release && addon.status === "available") return "install";
  return null;
}

export function downloadPercent(progress: ManagedAddon["progress"]) {
  return progress && progress[1] > 0 ? Math.min(100, Math.round(progress[0] / progress[1] * 100)) : null;
}
