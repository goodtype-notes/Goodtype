import {expect,it} from "vitest";
import {answerParts, sourceReferences} from "./references";
it("parses internal references without interpreting external links or HTML",()=>{
 expect(sourceReferences("See [Lecture](goodtype-source:page-004#block-2). ")).toEqual([{text:"See "},{text:"Lecture",pageId:"page-004",objectId:"block-2"},{text:". "}]);
 for(const text of ["[x](javascript:alert(1))","<img src=x>","[x](goodtype-source:../secret)"]) expect(sourceReferences(text)).toEqual([{text}]);
});

it("renders light Markdown in answers as text parts", () => {
 expect(answerParts("## Result\n- **Compression:** uses `eta_pol`.")).toEqual([
  {text:"Result",strong:true},{text:"\n• "},{text:"Compression:",strong:true},{text:" uses "},{text:"eta_pol",code:true},{text:"."}]);
 for(const text of ["a*b*c = 2*x","<b>x</b>","plain"]) expect(answerParts(text)).toEqual([{text}]);
});
