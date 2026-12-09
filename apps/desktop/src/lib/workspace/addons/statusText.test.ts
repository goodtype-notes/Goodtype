import { expect, it } from "vitest";
import { translate } from "../../i18n";
import { addonStatusText } from "./storeModel";

it("shows the handoff reason only in the grid status and preserves manifest compatibility details", () => {
  const conflict = { status: "missing-features", missingFeatures: "handoff-route-conflict", expectedApi: "0.2", foundApi: null } as const;
  expect(addonStatusText(conflict, translate)).toBe(translate("handoff.routeConflict"));
  expect(addonStatusText(conflict, translate, true)).toBe("Unavailable");
  expect(addonStatusText({ status: "missing-features", expectedApi: "0.2", foundApi: "feature-v2" }, translate))
    .toBe("Needs a newer Goodtype (feature-v2)");
});
