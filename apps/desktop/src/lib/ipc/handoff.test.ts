import { describe, expect, it } from "vitest";
import { relativeHandoffPath, sourceText, suggestedNotebookName, type HandoffSource, handoffDisplayTitle } from "./handoff";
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

it("projects only notebook paths inside the library, with Windows path forms",()=>{
  expect(relativeHandoffPath("C:/Library","C:/Library/Subject/Book")).toBe("Subject/Book");
  expect(relativeHandoffPath("C:/Library","c:/library/Book")).toBe("Book");
  expect(relativeHandoffPath("C:/Library","C:/Library-other/Book")).toBeNull();
  expect(relativeHandoffPath("C:/Library","C:/Elsewhere/Book")).toBeNull();
});

it("names a new notebook after the category and sheet number, else the PDF title",()=>{
  expect(suggestedNotebookName("Übung",[["exercise",null],["number",7]],"aero_A07")).toBe("Übung 7");
  expect(suggestedNotebookName("Übung",[["exercise",null]],"aero_A07")).toBe("aero_A07");
  expect(suggestedNotebookName("",[["number",3]],"Slides")).toBe("Slides");
  expect(suggestedNotebookName("Vorlesung",[],"")).toBe("Vorlesung");
});
