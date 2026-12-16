import {newStep,type Step} from "./researchGoals";
import type {TheoryRegion} from "./types";

export type CandidateSource={page:number;line:number;quote:string;digest:string};
export interface StepCandidate {title:string; origin:CandidateSource; card?:string; score:number}
const boundary=/(?:^|\s)(?:experiments?|introduction|related work|results|evaluation|conclusions?|references|appendix|acknowledg(?:e)?ments?|discussion|limitations?|abstract|supplementary|引言|绪论|相关工作|实验|结果|结论|参考文献|讨论|附录|致谢|摘要)(?:\s|$)/i;
const methods=/(?:\b(?:methods?|methodology|approach|algorithms?|architecture|framework|model(?:s)?|background|preliminaries|implementation|training|proof|procedure)\b|方法|模型|算法|原理|背景|预备知识|推导|流程|实现|训练)/i;
const algo=/^(?:Algorithm\s*\d+[.：:]?\s+|算法\s*[一二三四五六七八九十\d]+[.：:、]?\s*)\S/i;
const clean=(s:string)=>s.normalize("NFKC").replace(/\s+/g," ").trim();
const compact=(s:string)=>clean(s).toLowerCase().replace(/\s/g,"");
function tokens(s:string) {
  const terms=clean(s).toLowerCase().match(/[a-z0-9_]{2,}|[\p{Script=Han}]+/gu)??[];
  return new Set(terms.flatMap(t=>/^[\p{Script=Han}]/u.test(t)
    ? Array.from({length:Math.max(1,t.length-1)},(_,i)=>t.slice(i,i+2)):[t]));
}
function score(title:string,tags:Set<string>){
  const match=tokens(title);
  return [...tags].filter(w=>match.has(w)).length;
}
function citation(card:TheoryRegion,pages:string[],bodies:string[],digest:string) {
  const area=card.theory.area;
  if (area && area.digest!==digest) return;
  const quote=card.theory.start.text.trim();
  const text=compact(quote);
  const hits=text?bodies.flatMap((body,i)=>body.includes(text)?[i]:[]):[];
  const {prefix,suffix}=card.theory.start;
  const matches=hits.length>1?hits.filter(i=>bodies[i].includes(compact(prefix??"")+text+compact(suffix??""))):hits;
  const hit=area?.page ? area.page-1 : matches.length===1?matches[0]:-1;
  if (hit<0 || hit>=pages.length) return;
  const line=pages[hit].split("\n").findIndex(s=>!!text&&compact(s).includes(text));
  return {page:hit+1,line:Math.max(0,line+1),quote:quote.slice(0,150),digest};
}

// Candidates are excerpts, never synthesized claims. Section or algorithm
// detection provides a draft. Only explicitly accepted rows enter coverage.
export function suggestSteps(pages:string[],digest:string,cards:TheoryRegion[],title:string,active?:string|null,whole=false) {
  const scope:StepCandidate[]=[];
  const tags=tokens(title);
  const methodPages=new Set<number>();
  let inMethod=false;
  let inOtherSection=false;
  for (let p=0;p<pages.length;p++) {
    const lines=pages[p].split(/\r?\n/);
    for (let i=0;i<lines.length;i++){
      const quote=clean(lines[i]);
      if (!quote || quote.length>130) continue;
      const numbered=/^(\d{1,2}(?:\.\d{1,2})*)\.?\s+([A-Z\p{Script=Han}].*)$/u.exec(quote);
      const md=/^(#{1,6})\s+(.+)$/.exec(quote);
      const cn=/^第[一二三四五六七八九十\d]+[章节]\s*(.+)/.exec(quote);
      const algorithm=algo.test(quote);
      const heading=md?.[2]??numbered?.[2]??cn?.[1]??quote;
      const chapter=md?md[1].length<=2:numbered?!numbered[1].includes("."):!!cn;
      const formatted=!!(numbered||md||cn);
      if (!algorithm && (chapter || (!formatted && /^(?:methods?|methodology|experiments?|references|conclusion|实验|方法|参考文献)$/i.test(heading)))) {
        if(boundary.test(heading)) {inMethod=false;inOtherSection=true;continue;}
        if (methods.test(heading)) { inMethod=true;inOtherSection=false; }
        else if (chapter && /^[A-Z][a-z]{2,}/.test(heading)) {inMethod=false;inOtherSection=false;}
      }
      if(inMethod) methodPages.add(p+1);
      if(algorithm ? inOtherSection : !inMethod || !formatted || boundary.test(heading)) continue;
      if (algorithm) methodPages.add(p+1);
      if (!algorithm && chapter && !md && !cn) continue;
      if (!algorithm && /[.。;；,，]$/.test(heading)) continue;
      scope.push({title:quote.replace(/^#+\s*/,""),origin:{page:p+1,line:i+1,quote,digest},score:score(quote,tags)});
      if (scope.length>=500) break;
    }
    if (scope.length>=500) break;
  }
  const bodies=pages.map(compact);
  for (const card of cards) {
    if (card.muted) continue;
    const origin=citation(card,pages,bodies,digest);
    if (!origin || (whole && methodPages.size && !methodPages.has(origin.page))) continue;
    const points=score(card.label+" "+card.summary,tags)+(card.id===active?100:0);
    const index=scope.findIndex(c=>!c.card&&c.origin.page===origin.page&&
      (compact(c.title)===compact(card.label)||compact(c.origin.quote).startsWith(compact(origin.quote))&&origin.quote.length>=5));
    const item={title:card.label,origin,card:card.id,score:points};
    if(index>=0) scope[index]=item;
    else scope.push(item);
  }
  let ordered=scope.sort((a,b)=>a.origin.page-b.origin.page||a.origin.line-b.origin.line);
  if (!whole) {
    const hits=ordered.filter(item=>item.score);
    if(hits.length) ordered=hits;
    else if(ordered.some(item=>item.card)) ordered=ordered.filter(item=>item.card);
    else ordered=ordered.slice(0,12);
  }
  return ordered;
}
export function acceptCandidates(steps:Step[],candidates:StepCandidate[]) {
  const accepted:Step[]=[];
  for(const c of candidates){
    if(!c.title.trim()) continue;
    const known=[...steps,...accepted].some(s=>c.card?s.card===c.card:
      (s.origin?.digest===c.origin.digest&&s.origin.page===c.origin.page&&s.origin.line===c.origin.line));
    if (!known) accepted.push({...newStep(),title:c.title.trim(),card:c.card??"",origin:{...c.origin}});
  }
  return accepted;
}
export function splitStep(step:Step):Step{
  return {...newStep(),card:step.card,origin:step.origin?{...step.origin}:undefined,depth:step.depth??1};
}
