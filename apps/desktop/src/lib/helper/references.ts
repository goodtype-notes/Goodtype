/** Parse only app-internal source references; external links and HTML remain text. */
export function sourceReferences(text: string) {
 const parts: {text:string;pageId?:string;objectId?:string}[]=[];
 const pattern=/\[([^\]\n]{1,200})\]\(goodtype-source:([a-zA-Z0-9_-]+)(?:#([a-zA-Z0-9_-]+))?\)/g;
 let end=0;
 for(const match of text.matchAll(pattern)) {
  parts.push({text:text.slice(end,match.index)});
  parts.push({text:match[1],pageId:match[2],objectId:match[3]});
  end=match.index!+match[0].length;
 }
 parts.push({text:text.slice(end)});return parts;
}

export type AnswerPart = {text:string;pageId?:string;objectId?:string;strong?:boolean;code?:boolean};

/** Light Markdown for assistant answers: **bold**, `code`, # headings and - bullets. The output stays text parts, never HTML. */
export function answerParts(text: string): AnswerPart[] {
 return sourceReferences(text).flatMap(part=>part.pageId ? [part] : emphasis(part.text));
}

function emphasis(text: string): AnswerPart[] {
 const lines=text.replace(/^(\s*)[-*] (?=\S)/gm,"$1• ");
 const parts: AnswerPart[]=[];
 const pattern=/^#{1,6} +([^\n]+)$|\*\*([^*\n]+?)\*\*|__([^_\n]+?)__|`([^`\n]+)`/gm;
 let end=0;
 for(const match of lines.matchAll(pattern)) {
  if(match.index>end) parts.push({text:lines.slice(end,match.index)});
  if(match[4]!==undefined) parts.push({text:match[4],code:true});
  else parts.push({text:match[1] ?? match[2] ?? match[3],strong:true});
  end=match.index+match[0].length;
 }
 if(end<lines.length || !parts.length) parts.push({text:lines.slice(end)});
 return parts;
}

export type AnswerBlock = {kind:"text";text:string} | {kind:"table";head:string[];rows:string[][]};

const cells=(line:string)=>line.trim().replace(/^\||\|$/g,"").split("|").map(cell=>cell.trim());
const isRow=(line:string|undefined)=>line!==undefined && /^\s*\|.*\|\s*$/.test(line);
const isRule=(line:string|undefined)=>line!==undefined && /^\s*\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)*\|?\s*$/.test(line);

/** Split an answer into text and Markdown tables (a header row, a --- rule, then body rows). */
export function answerBlocks(text: string): AnswerBlock[] {
 const lines=text.split("\n");
 const blocks: AnswerBlock[]=[];
 let buffer: string[]=[];
 const flush=()=>{ if(buffer.length) blocks.push({kind:"text",text:buffer.join("\n")}); buffer=[]; };
 for(let i=0;i<lines.length;i++) {
  if(isRow(lines[i]) && isRule(lines[i+1])) {
   flush();
   const head=cells(lines[i]);
   const rows: string[][]=[];
   for(i+=2;i<lines.length && isRow(lines[i]);i++) rows.push(cells(lines[i]));
   blocks.push({kind:"table",head,rows});
   i--;
  } else buffer.push(lines[i]);
 }
 flush();
 return blocks;
}
