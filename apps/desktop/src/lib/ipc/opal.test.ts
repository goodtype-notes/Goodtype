import { describe, expect, it } from "vitest";
import { opalDisplayTitle } from "./opal";
describe("OPAL display titles", () => {
  it("removes one case-insensitive trailing PDF extension", () => {
    expect(opalDisplayTitle("aero1_A06.pdf")).toBe("aero1_A06");
    expect(opalDisplayTitle("Lecture.PDF")).toBe("Lecture");
    expect(opalDisplayTitle("lecture.pdf.pdf")).toBe("lecture.pdf");
    expect(opalDisplayTitle("lecture.pdf notes")).toBe("lecture.pdf notes");
    expect(opalDisplayTitle("")).toBe("");
  });
});
