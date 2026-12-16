import type { Bridge, TheoryLink, TheoryRegion } from "./types";
import { errorMessage } from "./errors";
import { resolveCodeRange } from "./resolveCodeRange";
import { inspectWire, type ScopeDepth } from "./wireReview";

export function optionsFor(regionId:string, links:readonly TheoryLink[]) {
  const seen = new Set<string>();
  let suggestions=0;
  const choices:TheoryLink[]=[];
  for (const link of links) {
    if (link.regionId!==regionId || link.muted || link.role!=="implements") continue;
    if (link.review!=="confirmed") { suggestions++; continue; }
    const c=link.code;
    const key=JSON.stringify([c.path,c.start,c.startColumn,c.end,c.endColumn]);
    if (seen.has(key)) continue;
    seen.add(key);
    choices.push(link);
  }
  return {links:choices,suggestions};
}

export interface ComparisonSide {
  link: TheoryLink;
  content: string;
  text: string;
  start: number;
  end: number;
  column?: number;
  endColumn?: number;
  moved?: boolean;
  error?: string;
}

/** Both views of a single file must come from the same disk read. A stale
 * selection must never use its cached excerpt as the current implementation. */
export async function readPair(links:[TheoryLink,TheoryLink],read:(path:string)=>Promise<string>) {
  const sources=new Map<string,Promise<string>>();
  return Promise.all(links.map(async (link):Promise<ComparisonSide>=>{
    const {code}=link;
    try {
      if (!sources.has(code.path)) sources.set(code.path,read(code.path));
      const content=await sources.get(code.path)!;
      const range=resolveCodeRange(content,code);
      if (range.status==="stale") throw new Error("片段已变化或无法唯一匹配，请先重新定位。");
      const {start,end}=range;
      return {link,content,start,end,moved:range.status==="moved",
        column:range.startColumn ?? code.startColumn ?? undefined,
        endColumn:range.endColumn ?? code.endColumn ?? undefined,
        text:content.split(/\r?\n/).slice(start-1,end).join("\n")};
    } catch (e) {
      return {link,content:"",text:"",start:code.start,end:code.end,error:errorMessage(e)};
    }
  }));
}

export function lineEvidence(left:Pick<ComparisonSide,"text"|"start">,right:Pick<ComparisonSide,"text"|"start">) {
  if (left.text===right.text) return {kind:"same" as const};
  const a=left.text.split("\n"), b=right.text.split("\n");
  let n=0;
  while(n<a.length && n<b.length && a[n]===b[n]) n++;
  return {kind:"changed" as const,left:n<a.length ? left.start+n : null,right:n<b.length ? right.start+n : null};
}

export function inspectComparison(side:ComparisonSide, region:TheoryRegion, bridge:Pick<Bridge,"inspectImplementation">, depth:ScopeDepth, files?:Map<string,string>) {
  return inspectWire({link:side.link,region},side.content,depth,bridge,{files});
}
