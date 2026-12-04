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
