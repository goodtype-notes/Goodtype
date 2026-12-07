import { contributionText, type AddonContribution } from "../ipc/addons";
import { clampPageLimit, type AppSettings, type HelperPermission } from "../settings";
import { LANGUAGES, translate, formatNumber, type Translator } from "../i18n";
import { addonPaletteId, paletteTools } from "../notebook/palette";

/**
 * What Settings holds, described as data rather than markup.
 *
 * The panel used to be one scrolling column of hand-written sections, so every new preference
 * cost another block of form markup and made the column longer than the one before it. Here a
 * setting is an object: it says what it is called, how it is read and written, and which group
 * it belongs to. The panel renders whatever this list contains, and the search field can only
 * exist because the list is inspectable.
 *
 * Adding a preference is one entry. Adding a group is one entry with a title.
 *
 * Values are clamped again in Rust; the ranges here are what the writer is offered, not a trust
 * boundary.
 */

/**
 * What a setting can ask the app to *do*, as opposed to a value it can store.
 *
 * The schema says which action an entry offers; the panel's caller says what that action is. A
 * diagnostic belongs in Settings rather than one tap from the page, but it is not a preference,
 * so it needs somewhere to send the request.
 */
export type SettingActions = { restartForUpdate?: () => Promise<void>; openMetrics: () => void; changePython: () => void; browseAddons?: () => void };

export type SettingControl =
  | { kind: "addonPolicy"; preference: "autoCheck" | "allowDirectApply" }
  | {
      kind: "toggle";
      read: (settings: AppSettings) => boolean;
      write: (settings: AppSettings, value: boolean) => AppSettings;
      /** True while the switch may not be flipped; the hint should say why. */
      locked?: (settings: AppSettings) => boolean;
    }
  | {
      kind: "choice" | "select";
      options: { value: string; label: string; hint?: string }[];
      read: (settings: AppSettings) => string;
      write: (settings: AppSettings, value: string) => AppSettings;
    }
  | {
      kind: "action";
      buttonLabel: string;
      run: (actions: SettingActions) => void;
    }
  | {
      kind: "slider";
      min: number;
      max: number;
      step: number;
      /** How the number is shown. A raw 0.35 means nothing to the writer on its own. */
      format: (value: number) => string;
      read: (settings: AppSettings) => number;
      write: (settings: AppSettings, value: number) => AppSettings;
    }
  | {
      kind: "number";
      min: number;
      max: number;
      read: (settings: AppSettings) => number;
      write: (settings: AppSettings, value: number) => AppSettings;
    };

export type SettingItem = {
  id: string;
  label: string;
  hint?: string;
  section?: string;
  /** Words that should find this setting but do not appear in its own text. */
  keywords?: string[];
  control: SettingControl;
};

export type SettingGroup = {
  id: string;
  title: string;
  /** Drawn in the sidebar. Stroke paths on a 24 viewBox, like every other icon in the app. */
  icon: string;
  blurb?: string;
  items: SettingItem[];
};

export function settingGroups(t: Translator = translate, fonts: string[] = [], aiEnabled = false, themes: { value: string; label: string }[] = [], addons: AddonContribution[] = [], locale = "en"): SettingGroup[] { const groups: SettingGroup[] = [
  {
    id: "appearance",
    title: t("workspace.appearance"),
    icon: "M12 3a9 9 0 1 0 0 18h2a2 2 0 0 0 0-4h-1a2 2 0 0 1 0-4h3a5 5 0 0 0 0-10z",
    items: [{
      id: "theme",
      label: t("contentPacks.theme"),
      control: {
        kind: "select",
        options: [{ value: "", label: t("contentPacks.defaultTheme") }, ...themes],
        read: settings => themes.some(theme => theme.value === settings.themeId) ? settings.themeId : "",
        write: (settings, themeId) => ({ ...settings, themeId }),
      },
    }, {
      id: "uiLanguage",
      label: t("language.title"),
      hint: t("language.hint"),
      keywords: t("language.search").split(" "),
      control: {
        kind: "choice",
        options: [...LANGUAGES],
        read: (settings) => settings.uiLanguage,
        write: (settings, value) => ({ ...settings, uiLanguage: value === "de" ? "de" : "en" }),
      },
    }],
  },
  {
    id: "pen",
    title: t("workspace.pen"),
    icon: "M15.5 3.5l5 5-9.5 9.5-5.5 1.5 1.5-5.5 9.5-9.5zM6 20l1.2-3.6",
    blurb:
      t("workspace.nibWidthAndColourLiveOnThe"),
    items: [
      {
        id: "pressureEnabled",
        label: t("workspace.useStylusPressure"),
        hint: t("workspace.offGivesEveryPressureSensitivePenA"),
        keywords: [t("settingsSearch.pressureEnabled")],
        control: {
          kind: "toggle",
          read: (settings) => settings.pressureEnabled,
          write: (settings, value) => ({ ...settings, pressureEnabled: value }),
        },
      },
      {
        id: "curve",
        label: t("workspace.pressureCurve"),
        hint: t("workspace.belowMakesALightTouchDrawHeavier"),
        keywords: [t("settingsSearch.curve")],
        control: {
          kind: "slider",
          min: 0.25,
          max: 3,
          step: 0.05,
          format: (value) => formatNumber(value, { minimumFractionDigits: 2, maximumFractionDigits: 2 }),
          read: (settings) => settings.calibration.curve,
          write: (settings, value) => ({
            ...settings,
            calibration: { ...settings.calibration, curve: value },
          }),
        },
      },
      {
        id: "smoothing",
        label: t("workspace.strokeSmoothing"),
        hint: t("workspace.steadiesALineAsItIsDrawn"),
        keywords: [t("settingsSearch.smoothing")],
        control: {
          kind: "slider",
          min: 0,
          max: 0.8,
          step: 0.05,
          format: (value) => formatNumber(value, { minimumFractionDigits: 2, maximumFractionDigits: 2 }),
          read: (settings) => settings.calibration.smoothing,
          write: (settings, value) => ({
            ...settings,
            calibration: { ...settings.calibration, smoothing: value },
          }),
        },
      },
      {
        id: "drawAndHoldShapes",
        label: t("workspace.drawAndHoldForShapes"),
        hint: t("workspace.pauseAtTheEndOfADeliberate"),
        keywords: [t("settingsSearch.drawAndHoldShapes")],
        control: {
          kind: "toggle",
          read: (settings) => settings.drawAndHoldShapes,
          write: (settings, value) => ({ ...settings, drawAndHoldShapes: value }),
        },
      },
      {
        id: "drawWithFinger",
        label: t("workspace.drawWithFinger"),
        hint: t("workspace.oneFingerUsesTheToolInHand"),
        keywords: [t("settingsSearch.drawWithFinger")],
        control: {
          kind: "toggle",
          read: (settings) => settings.drawWithFinger,
          write: (settings, value) => ({ ...settings, drawWithFinger: value }),
        },
      },
      {
        id: "touchHistory",
        label: t("workspace.doubleTapWithTwoFingersToUndo"),
        hint: t("workspace.threeFingersRedoUseTwoQuickTaps"),
        keywords: [t("settingsSearch.touchHistory")],
        control: {
          kind: "toggle",
          read: (settings) => settings.touchHistory,
          write: (settings, value) => ({ ...settings, touchHistory: value }),
        },
      },
      {
        id: "handwritingIndex",
        label: t("workspace.handwritingIndex"),
        hint: t("workspace.handwritingIndexHint"),
        keywords: [t("settingsSearch.handwritingIndex")],
        control: {
          kind: "choice",
          options: [
            { value: "on", label: t("workspace.handwritingIndexOn") },
            { value: "plugged", label: t("workspace.handwritingIndexPlugged"), hint: t("workspace.handwritingIndexPluggedHint") },
            { value: "off", label: t("workspace.handwritingIndexOff") },
          ],
          read: (settings) => settings.handwritingIndex,
          write: (settings, value) => ({ ...settings, handwritingIndex: value as AppSettings["handwritingIndex"] }),
        },
      },
      {
        id: "penSideButton",
        label: t("workspace.penSideButton"),
        hint: t("workspace.holdTheButtonOnTheBarrelWhile"),
        keywords: [t("settingsSearch.penSideButton")],
        control: {
          kind: "choice",
          options: [
            { value: "eraser", label: t("workspace.eraser") },
            { value: "lasso", label: t("workspace.lasso"), hint: t("workspace.circleInkToSelectIt") },
            { value: "none", label: t("workspace.nothing"), hint: t("workspace.thePenKeepsWriting") },
          ],
          read: (settings) => settings.penSideButton,
          write: (settings, value) => ({
            ...settings,
            penSideButton: value as AppSettings["penSideButton"],
          }),
        },
      },
    ],
  },
  {
    id: "palette",
    title: t("workspace.palette"),
    icon: "M4 7h16M4 12h16M4 17h16M9 4v16",
    blurb:
      t("workspace.takeToolsYouNeverUseOffThe"),
    items: [
      ...paletteTools(t).map(tool => paletteToggle(tool.id, tool.label, t)),
      ...addons.filter(addon => addon.enabled).flatMap(addon => (addon.tools ?? []).map(tool => ({
        ...paletteToggle(addonPaletteId(addon.addonId, tool.id), contributionText(addon, tool.label, locale), t),
        hint: contributionText(addon, "name", locale),
        section: t("workspace.paletteFromAddons"),
      }))),
    ],
  },
  {
    id: "editing",
    title: t("workspace.editing"),
    icon: "M4 7h16M4 12h10M4 17h13",
    items: [
      {
        id: "inlineTextFont",
        label: t("settings.inlineTextFont"),
        hint: t("settings.inlineTextFontHint"),
        keywords: t("settings.inlineTextFontSearch").split(" "),
        control: {
          kind: "select",
          options: [{ value: "", label: t("settings.inheritBlockFont") }, ...fonts.map(font => ({ value: font, label: font }))],
          read: settings => settings.inlineTextFont,
          write: (settings, value) => ({ ...settings, inlineTextFont: value }),
        },
      },
      {
        id: "undoScope",
        label: t("workspace.undoReaches"),
        hint: t("workspace.whatCtrlZStepsBackThrough"),
        keywords: [t("settingsSearch.undoScope")],
        control: {
          kind: "choice",
          options: [
            { value: "page", label: t("editor.thisPage"), hint: t("workspace.onlyThePageInView") },
            { value: "notebook", label: t("editor.wholeNotebook"), hint: t("workspace.theMostRecentChangeAnywhere") },
          ],
          read: (settings) => settings.undoScope,
          write: (settings, value) => ({
            ...settings,
            undoScope: value as AppSettings["undoScope"],
          }),
        },
      },
      {
        id: "snapToObjects",
        label: t("settings.snapToObjects"),
        hint: t("settings.snapToObjectsHint"),
        keywords: t("settings.snapToObjectsSearch").split(" "),
        control: {
          kind: "toggle",
          read: (settings) => settings.snapToObjects,
          write: (settings, value) => ({ ...settings, snapToObjects: value }),
        },
      },
      {
        id: "pullToAddPage",
        label: t("workspace.pullPastTheLastPageToAdd"),
        hint: t("workspace.keepScrollingAtTheEndOfThe"),
        keywords: [t("settingsSearch.pullToAddPage")],
        control: {
          kind: "toggle",
          read: (settings) => settings.pullToAddPage,
          write: (settings, value) => ({ ...settings, pullToAddPage: value }),
        },
      },
      {
        id: "pageTextLineWrap",
        label: t("workspace.wrapLongEditorLines"),
        hint: t("workspace.keepsProseVisibleWithoutWritingLineBreaks"),
        keywords: [t("settingsSearch.pageTextLineWrap")],
        control: {
          kind: "toggle",
          read: (settings) => settings.pageTextLineWrap,
          write: (settings, value) => ({ ...settings, pageTextLineWrap: value }),
        },
      },
      {
        id: "pageTextBaselineGrid",
        label: t("workspace.snapBlocksToPaperRhythm"),
        hint: t("workspace.headingsAndDisplayEquationsReserveWholePaper"),
        keywords: [t("settingsSearch.pageTextBaselineGrid")],
        control: {
          kind: "toggle",
          read: (settings) => settings.pageTextBaselineGrid,
          write: (settings, value) => ({ ...settings, pageTextBaselineGrid: value }),
        },
      },
    ],
  },
  {
    id: "typst",
    title: "Typst",
    icon: "M5 4.5h14M12 4.5v15M8 19.5h8",
    items: [
      {
        id: "remotePackages",
        label: t("workspace.downloadPackagesFromTypstUniverse"),
        hint: t("workspace.fetchesAnImportedPackageTheFirstTime"),
        keywords: [t("settingsSearch.remotePackages")],
        control: {
          kind: "toggle",
          read: (settings) => settings.remotePackages,
          write: (settings, value) => ({ ...settings, remotePackages: value }),
        },
      },
    ],
  },
  {
    id: "python",
    title: "Python",
    icon: "M4 5h16M4 12h16M4 19h16",
    items: [{
      id: "pythonRuntime",
      label: t("calculation.pythonRuntime"),
      hint: t("calculation.pythonRuntimeHint"),
      keywords: [t("calculation.pythonRuntimeSearch")],
      control: { kind: "action", buttonLabel: t("calculation.changePython"), run: actions => actions.changePython() },
    }, {
      id: "pythonPackageDownloads",
      label: t("calculation.downloadPackages"),
      hint: t("calculation.downloadHint"),
      keywords: [t("calculation.downloadSearch")],
      control: { kind: "toggle", read: settings => settings.pythonPackageDownloads,
        write: (settings, value) => ({ ...settings, pythonPackageDownloads: value }) },
    }],
  },
  {
    id: "motion",
    title: t("workspace.motion"),
    icon: "M4 12h5l2-5 3 10 2-5h4",
    items: [
      {
        id: "touchGlide",
        label: t("workspace.touchGlide"),
        hint: t("workspace.howFarTheCanvasKeepsTravellingAfter"),
        keywords: [t("settingsSearch.touchGlide")],
        control: {
          kind: "slider",
          min: 0,
          max: 4,
          step: 0.1,
          format: (value) => `${Math.round(value * 50)}%`,
          read: (settings) => settings.touchGlide,
          write: (settings, value) => ({ ...settings, touchGlide: value }),
        },
      },
      {
        id: "reducedMotion",
        label: t("workspace.reduceMotion"),
        hint: t("workspace.skipsSmoothScrollingAndAnimatedTransitions"),
        keywords: [t("settingsSearch.reducedMotion")],
        control: {
          kind: "toggle",
          read: (settings) => settings.reducedMotion,
          write: (settings, value) => ({ ...settings, reducedMotion: value }),
        },
      },
    ],
  },
  {
    id: "diagnostics",
    title: t("workspace.diagnostics"),
    icon: "M12 7v5l3.5 2M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17z",
    blurb: t("workspace.localMeasurementsOnlyNothingHereLeavesThis"),
    items: [
      {
        id: "metrics",
        label: t("workspace.timingEvidence"),
        hint: t("workspace.strokeLatencyAndCompileTimingsMeasuredOn"),
        keywords: [t("settingsSearch.metrics")],
        control: {
          kind: "action",
          buttonLabel: t("workspace.open"),
          run: (actions) => actions.openMetrics(),
        },
      },
    ],
  },
  {
    id: "aiHelper", title: t("helper.title"), icon: "M5 5h14v10H10l-5 4Z",
    blurb: t("helper.about"), items: [
      { id: "helperEnabled", label: t("helper.enable"), keywords: [...t("helper.search").split(" "), ...t("codex.search").split(" ")], control: { kind: "toggle", read: s => s.aiHelper.enabled, write: (s, enabled) => ({ ...s, aiHelper: { ...s.aiHelper, enabled } }) } },
      { id: "helperUsage", label: t("helper.usage"), hint: t("helper.usageHint"), control: { kind: "choice", options: [{ value: "low", label: t("helper.low"), hint: t("helper.lowHint") }, { value: "balanced", label: t("helper.balanced"), hint: t("helper.balancedHint") }, { value: "detailed", label: t("helper.detailed"), hint: t("helper.detailedHint") }], read: s => s.aiHelper.usage, write: (s, usage) => ({ ...s, aiHelper: { ...s.aiHelper, usage: usage as AppSettings["aiHelper"]["usage"] } }) } },
      { id: "helperWebSearch", label: t("helper.webSearch"), hint: t("helper.webHint"), control: { kind: "toggle", read: s => s.aiHelper.webSearch, write: (s, webSearch) => ({ ...s, aiHelper: { ...s.aiHelper, webSearch } }) } },
      { id: "helperPageLimit", label: t("helper.pageLimit"), hint: t("helper.pageLimitHint"), control: { kind: "number", min: 1, max: 100, read: s => s.aiHelper.pageLimit, write: (s, pageLimit) => ({ ...s, aiHelper: { ...s.aiHelper, pageLimit: clampPageLimit(pageLimit) } }) } },
      ...(["pages", "presets", "pageNames"] as const).map(key => {
        const name = ({ pages: "Pages", presets: "Presets", pageNames: "Names" } as const)[key];
        return { id: `helperPermission${name}`, label: t(`helper.permission${name}`), hint: t(`helper.permission${name}Hint`), control: { kind: "choice" as const, options: (["allow", "ask", "never"] as const).map(value => {
          const word = ({ allow: "Allow", ask: "Ask", never: "Never" } as const)[value];
          return { value, label: t(`helper.permission${word}`), hint: t(`helper.permission${word}Hint`) };
        }), read: (s: AppSettings) => s.aiHelper.permissions[key], write: (s: AppSettings, value: string) => ({ ...s, aiHelper: { ...s.aiHelper, permissions: { ...s.aiHelper.permissions, [key]: value as HelperPermission } } }) } };
      }),
      ...(["blocks", "pageText", "newPages", "cells"] as const).map(key => {
        const name = ({ blocks: "Blocks", pageText: "PageText", newPages: "NewPages", cells: "Cells" } as const)[key];
        return { id: `helperChange${name}`, label: t(`helper.change${name}`), hint: t(`helper.change${name}Hint`), control: { kind: "choice" as const, options: [
          { value: "ask", label: t("helper.changeReview"), hint: t("helper.changeReviewHint") },
          { value: "never", label: t("helper.changeOff"), hint: t("helper.changeOffHint") },
        ], read: (s: AppSettings) => s.aiHelper.permissions[key], write: (s: AppSettings, value: string) => ({ ...s, aiHelper: { ...s.aiHelper, permissions: { ...s.aiHelper.permissions, [key]: value as HelperPermission } } }) } };
      }),
      { id: "helperSearch", label: t("helper.search_pages"), hint: t("helper.search_pagesHint"), control: { kind: "choice", options: [
        { value: "allow", label: t("helper.permissionAllow"), hint: t("helper.search_pagesAllowHint") },
        { value: "never", label: t("helper.changeOff"), hint: t("helper.search_pagesOffHint") },
      ], read: s => s.aiHelper.permissions.search, write: (s, value) => ({ ...s, aiHelper: { ...s.aiHelper, permissions: { ...s.aiHelper.permissions, search: value as HelperPermission } } }) } },
    ],
  },
];
  groups.push({
    id: "updates", title: t("appUpdates.title"), blurb: t("appUpdates.privacy"), icon: "M12 3v12m-5-5 5 5 5-5M4 17v4h16v-4",
    items: [{ id: "autoCheckAppReleases", label: t("appUpdates.auto"), control: { kind: "toggle", read: s => s.autoCheckAppReleases, write: (s, enabled) => ({ ...s, autoCheckAppReleases: enabled }) } },
      { id: "includeBetaReleases", label: t("appUpdates.beta"), control: { kind: "toggle", read: s => s.includeBetaReleases, write: (s, enabled) => ({ ...s, includeBetaReleases: enabled }) } }],
  });
  groups.push({
    id: "addons",
    title: t("addons.manager.title"),
    icon: "M4 4h7v5h2V4h7v7h-5v2h5v7h-7v-5h-2v5H4v-7h5v-2H4z",
    items: [
      {
        id: "developerMode",
        label: t("developer.title"), hint: t("developer.hint"),
        control: { kind: "toggle", read: settings => settings.developerMode || Boolean(settings.developerModeForced), locked: settings => Boolean(settings.developerModeForced), write: (settings, developerMode) => ({ ...settings, developerMode }) },
      }, {
        id: "addons:direct-apply",
        label: t("addons.manager.global"),
        hint: t("addons.manager.globalHint"),
        keywords: t("addons.manager.search").split(" "),
        control: { kind: "addonPolicy", preference: "allowDirectApply" },
      },
      {
        id: "addons:auto-check",
        label: t("addons.manager.autoCheck"),
        hint: t("addons.manager.autoCheckHint"),
        keywords: t("addons.manager.search").split(" "),
        control: { kind: "addonPolicy", preference: "autoCheck" },
      },
      {
        id: "addons:browse",
        label: t("addons.manager.title"),
        keywords: t("addons.manager.search").split(" "),
        control: { kind: "action", buttonLabel: t("addons.store.browse"), run: actions => actions.browseAddons?.() },
      },
    ],
  });
  if (aiEnabled) return groups;
  const enable = groups.find(group => group.id === "aiHelper")!.items[0];
  return groups.filter(group => group.id !== "aiHelper").map(group => group.id === "appearance" ? { ...group, items: [...group.items, enable] } : group);
}

/** At least one pen stays on the bar; Rust holds the same line for an edited settings file. */
function lastPenShown(settings: AppSettings, id: AppSettings["hiddenTools"][number]): boolean {
  const otherPen = id === "pen-1" ? "pen-2" : id === "pen-2" ? "pen-1" : null;
  return (
    otherPen !== null &&
    !settings.hiddenTools.includes(id) &&
    settings.hiddenTools.includes(otherPen)
  );
}

function paletteToggle(id: AppSettings["hiddenTools"][number], label: string, t: Translator): SettingItem {
  return {
    id: `palette-${id}`,
    label,
    hint: id === "pen-1" || id === "pen-2" ? t("workspace.atLeastOnePenStaysOnThe") : undefined,
    keywords: [t("settingsSearch.palette")],
    control: {
      kind: "toggle",
      read: (settings) => !settings.hiddenTools.includes(id),
      write: (settings, shown) => ({
        ...settings,
        hiddenTools: shown
          ? settings.hiddenTools.filter((hidden) => hidden !== id)
          : [...settings.hiddenTools.filter((hidden) => hidden !== id), id],
      }),
      locked: (settings) => lastPenShown(settings, id),
    },
  };
}

/** One flat row per setting, carrying the group it came from so a result can say where it lives. */
export type SettingHit = { group: SettingGroup; item: SettingItem };

/**
 * Settings matching `query`, across every group.
 *
 * Matches the label, the hint, the group title and the hidden keywords, so "stabiliser" finds
 * smoothing and "offline" finds the package switch — the words a writer reaches for are rarely
 * the words on the control.
 */
export function searchSettings(query: string, groups = settingGroups()): SettingHit[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return [];
  const words = needle.split(/\s+/);
  return groups.flatMap((group) =>
    group.items.map((item) => ({ group, item })),
  ).filter(({ group, item }) => {
    const actionLabel = item.control.kind === "action" ? item.control.buttonLabel : "";
    const haystack = [group.title, item.label, actionLabel, item.hint ?? "", ...(item.keywords ?? [])]
      .join(" ")
      .toLowerCase();
    return words.every((word) => haystack.includes(word));
  });
}
