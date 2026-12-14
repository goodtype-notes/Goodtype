import { expect, it } from "vitest";
import { translate } from "../i18n";
import { artworkDetail, importerInstallReason } from "../ipc/importer";

it("shows an artwork reason even when it does not use the English page format", () => {
  expect(artworkDetail("Seite 4 enthält nicht unterstützte Formen", translate))
    .toBe("Seite 4 enthält nicht unterstützte Formen");
  expect(artworkDetail("page 4 needs vector artwork (clipping mask)", translate))
    .toBe(translate("library.page2", { value1: "4", value2: "clipping mask" }));
});

it("maps every Rust install problem to its own localized reason", () => {
  expect((["missingFeatures", "download", "verify", "probe", "policy", "unavailable"] as const).map(
    problem => importerInstallReason(problem, translate),
  )).toEqual([
    "Needs a newer Goodtype.",
    "The addon download failed.",
    "The downloaded package could not be verified.",
    "The addon failed its startup check.",
    "Goodtype could not apply the addon permissions.",
    "A compatible download is unavailable.",
  ]);
});
