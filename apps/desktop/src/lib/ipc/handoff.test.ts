import { describe, expect, it } from "vitest";
import { sourceText, type HandoffSource, handoffDisplayTitle } from "./handoff";
describe("handoff display titles", () => {
  it("removes one case-insensitive trailing PDF extension", () => {
    expect(handoffDisplayTitle("aero1_A06.pdf")).toBe("aero1_A06");
    expect(handoffDisplayTitle("Lecture.PDF")).toBe("Lecture");
    expect(handoffDisplayTitle("lecture.pdf.pdf")).toBe("lecture.pdf");
    expect(handoffDisplayTitle("lecture.pdf notes")).toBe("lecture.pdf notes");
    expect(handoffDisplayTitle("")).toBe("");
  });
});

it("uses the contributing addon's plain string tables in the chosen UI language", () => {
  const source: HandoffSource = {addonId:"example",declaration:{route:"receive",folder:"Example",label:"source"},strings:{en:{source:"Example"},de:{source:"Beispiel"}}};
  expect(sourceText(source,"source","de")).toBe("Beispiel");
  expect(sourceText(source,"source","en")).toBe("Example");
  expect(sourceText(source,"source","unknown")).toBe("Example");
});
