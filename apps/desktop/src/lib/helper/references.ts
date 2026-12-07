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
