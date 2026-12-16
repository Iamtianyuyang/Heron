import { describe, it, expect, vi } from "vitest";
import { attachCards, arxivEdition, bibliography, changedPages, repositoryLinks } from "../paperLibrary";
import { changeScope, canShare, compareCopies, cardCopy, replaceText } from "../cardSharing";
import { candidatePacket,candidateLinks } from "../candidateReview";
import { arxivNumber, githubName, fetchPaper } from "../researchNetwork";
import type { Paper } from "../paperLibrary";
import { shareKnowledge, selectKnowledge, semanticPool, rankKnowledge } from "../knowledgeSelection";
import { compactLines } from "../readingPreferences";
import { applyHunks, parseProposal } from "../reviewPacket";
import { resumeRange } from "../researchHistory";
import { assess, coverage, newGoal, newStep } from "../researchGoals";
import { suggestPairs, matchSelections } from "../matchTable";
import { asMarkdown, paragraph, parseBlocks, updateSource, draftPath, saveWriting, citationPath, type Reference } from "../writing";
import type { Bridge, CodeSelection, TheoryLinksView } from "../types";

function fixture() {
  return { file: {schema:3,regions:[{id:"r",label:"beta",summary:"noise",review:"confirmed",
    theory:{path:"papers/p.pdf",start:{text:"noise",hash:"h"},end:{text:"noise",hash:"h"}}}],
    links:[{id:"l",regionId:"r",review:"confirmed",code:{path:"code/test.py",start:1,end:1,snippet:"x = a()"}}]},
    warnings:[],skippedRecords:0 } as unknown as TheoryLinksView;
}
describe("local research boundaries",()=>{
  it("limits public research identifiers and rejects non-progressing streams",async()=>{
    expect(arxivNumber("https://arxiv.org/pdf/2006.11239v2.pdf")).toBe("2006.11239v2");
    expect(arxivNumber("https://arxiv.org.example.org/pdf/2006.11239")).toBeUndefined();
    expect(githubName("https://github.com/hojonathanho/diffusion.git")).toBe("hojonathanho/diffusion");
    expect(githubName("https://github.com/hojonathanho/diffusion/../ui")).toBeUndefined();
    const bridge={lookupResearch:async()=>JSON.stringify({next:0,total:30,done:false,data:""})} as unknown as Bridge;
    await expect(fetchPaper(bridge,"2006.11239",()=>{})).rejects.toThrow(/不完整/);
  });
  it("only sends project-approved card content for ranking and rejects incomplete batches",async()=>{
    const card=fixture().file.regions[0];
    const p={id:"digest",title:"hidden title",scope:{r:["root"],private:[],other:["elsewhere"],also:["root"]},
      cards:[card,{...card,id:"also",summary:"noise 2"},{...card,id:"ask",summary:"hidden"},{...card,id:"private"},{...card,id:"other"}]} as unknown as Paper;
    const rows=semanticPool([p],"root");
    expect(rows.map(r=>r.id)).toEqual(["digest/r","digest/also"]);
    const lookupResearch=vi.fn().mockResolvedValueOnce("[0.1,0.95]").mockResolvedValueOnce("[]");
    const bridge={lookupResearch} as unknown as Bridge;
    const model={name:"demo",digest:"abc"};
    expect((await rankKnowledge(bridge,model,"term",rows))[0].id).toBe("digest/also");
    expect(JSON.parse(lookupResearch.mock.calls[0][0].slice(5))).toEqual({model:"demo",digest:"abc",input:["term","beta\nnoise","beta\nnoise 2"]});
    await expect(rankKnowledge(bridge,model,"term",rows)).rejects.toThrow(/不完整/);
  });
  it("exports only explicitly selected, permitted titles and notes",()=>{
    const card=fixture().file.regions[0];
    const p={id:"file-digest",title:"hidden title",cards:[card,{...card,id:"other",summary:"another"}]} as unknown as Paper;
    expect(selectKnowledge([p],"root","beta")).toHaveLength(2);
    const ids=["file-digest/r"];
    expect(JSON.parse(shareKnowledge([p],"root",ids))).toEqual([{card:"beta",text:"noise"}]);
    p.scope={r:[]};
    expect(()=>shareKnowledge([p],"root",ids)).toThrow();
  });
  it("does not change project scope during a text edit",()=>{
    const paper={scope:{r:["one"]}} as unknown as Paper;
    expect(changeScope(paper,"r","keep","two")).toEqual({r:["one"]});
    expect(canShare(paper,"r","two")).toBe(false);
    paper.scope=changeScope(paper,"r","add","two");
    expect(canShare(paper,"r","one")).toBe(true);
    expect(canShare(paper,"r","two")).toBe(true);
    paper.scope=changeScope(paper,"r","remove","one");
    expect(canShare(paper,"r","one")).toBe(false);
    paper.scope=changeScope(paper,"r","private");
    expect(canShare(paper,"r","two")).toBe(false);
  });
  it("compares against the last accepted card and keeps the project anchor",()=>{
    const v=fixture(),copy=v.file.regions[0],path=copy.theory.path;
    const base={r:cardCopy(copy)};
    const paper={cards:[{...copy,summary:"master"}]} as unknown as Paper;
    const check=()=>compareCopies(paper,"root",path,v,base);
    expect(check()[0].state).toBe("论文库已更新");
    copy.summary="local";
    expect(check()[0].state).toBe("两边均有修改");
    const updated=replaceText(v.file.regions,paper.cards[0]);
    expect(updated[0].summary).toBe("master");
    expect(updated[0].theory).toBe(copy.theory);
    expect(copy.summary).toBe("local");
    paper.scope={r:[]};
    expect(check()).toEqual([]);
  });
  it("validates agent evidence against full current source before confirmation",async()=>{
    const view=fixture();
    const suggestion={file:"code/other.py",start:2,excerpt:"y = f()",mapping:"y",evidence:"p4",uncertainty:""};
    const data={format:"heron-candidates-v1",regionId:"r",paper:"papers/p.pdf",quote:"noise",candidates:[suggestion]};
    const raw=()=>candidatePacket(JSON.stringify(data),view)!;
    const bridge={readProjectFile:async()=>({content:"# header\ny = f()"})} as unknown as Bridge;
    const result=await candidateLinks(raw(),[0],view,bridge,()=>false);
    expect(result.links.at(-1)).toMatchObject({source:"agent",review:"confirmed",note:"p4\ny"});
    expect(view.file.links).toHaveLength(1);
    await expect(candidateLinks(raw(),[0],view,bridge,()=>true)).rejects.toThrow(/未保存/);
    suggestion.excerpt="y = f";
    await expect(candidateLinks(raw(),[0],view,bridge,()=>false)).rejects.toThrow(/原文不符/);
    suggestion.file="code/../secret.py";
    expect(raw).toThrow();
  });
});
describe("reading and evidence",()=>{
  it("retains evidence pages and versions and never treats arbitrary URLs as repo links",()=>{
    expect(arxivEdition("arXiv:2006.11239v2 [cs.LG]")).toBe("arXiv:2006.11239v2");
    expect(repositoryLinks(["https://example.org/org/repo", "https://github.com/org/test.git.\n1","github.com/org/test"])).toMatchObject([{page:2,url:"https://github.com/org/test"}]);
    expect(repositoryLinks(["github.com/org/test/commit/abc"])[0].revision).toBe("abc");
    expect(changedPages(["one  two","abc"],["one two","abd","c"]).map(c=>c.page)).toEqual([2,3]);
  });
  it("accepts read-only Zotero and CSL metadata and ignores note contents",()=>{
    expect(bibliography(JSON.stringify([{key:"k",data:{title:"Paper",creators:[{firstName:"J",lastName:"Ho"}],tags:[{tag:"deep"}],note:"private"}},
      {id:"c",title:"v2",author:[{family:"Ho"}]}]))).toEqual([
      {zotero:"k",title:"Paper",authors:"J Ho",tags:"deep"},{zotero:"c",title:"v2",authors:"Ho",tags:""}]);
  });
  it("reuses identical cards but never overwrites project changes",()=>{
    const v=fixture(), card=v.file.regions[0];
    expect(attachCards(v,"papers/p.pdf",[card])).toBeNull();
    expect(()=>attachCards(v,"papers/p.pdf",[{...card,label:"overwritten"}])).toThrow();
    expect(()=>attachCards({...v,skippedRecords:1},"x",[])).toThrow();
    expect(attachCards(v,"p2",[{...card,id:"r2"}])?.regions[1].theory.path).toBe("p2");
    expect(v.file.regions).toHaveLength(1);
  });
  it("focuses crossing or dense lines and honors full view",()=>{
    expect(compactLines("auto",[[1,2],[2,3],[3,4]])).toBe(false);
    expect(compactLines("auto",[[1,5],[2,3]])).toBe(true);
    expect(compactLines("auto",[[1,2],[2,3],[3,4],[4,5]])).toBe(true);
    expect(compactLines("all",[[1,5],[2,3]])).toBe(false);
  });
  it("does not infer a cross product of two sets of selections",async()=>{
    const selected:CodeSelection={path:"code/test.py",startLine:1,endLine:1,text:"x = a()"};
    expect(suggestPairs(["r","s"],[selected,selected])).toEqual(["r:0","s:1"]);
    expect(suggestPairs(["r"],[selected,selected])).toEqual(["r:0","r:1"]);
    const bridge={readProjectFile:async()=>({content:"changed"})} as unknown as Bridge;
    await expect(matchSelections(fixture(),["r:0"],[selected],bridge)).rejects.toThrow(/变化/);
  });
});
describe("resuming and reviewing",()=>{
  it("uses exact locations only for unique matches",()=>{
    const original="a\nb\nc";
    expect(resumeRange(original,"shift\n"+original,1,3)).toMatchObject({status:"located",line:2});
    expect(resumeRange(original,original+"\n"+original,1,3)).toMatchObject({status:"ambiguous",matches:[1,4]});
    expect(resumeRange(original,"a\nz\nc",1,3)).toMatchObject({status:"changed",latest:"a\nz\nc"});
    expect(resumeRange(original,"d",1,3).status).toBe("unknown");
  });
  it("reopens affected evidence for a direct helper change but tolerates line shifts",()=>{
    const v=fixture(),goal=newGoal("papers/p.pdf"),s=newStep(v.file.regions[0]);
    goal.steps.push(s);
    const source = "x = a()\ndef a():\n  return 1";
    const check=(body:string)=>assess(s,v.file.links,{"code/test.py":body});
    expect(check(source)).toMatchObject({located:true,reviewed:false,verified:false});
    s.approved=check(source).fingerprint;s.reviewed=true;s.evidence="report.md";
    expect(check("# header\n"+source)).toMatchObject({verified:true,stale:false});
    expect(check(source.replace("1","2"))).toMatchObject({verified:false,stale:true});
    expect(coverage(goal,v.file.links,{})).toMatchObject({verified:0,linked:0,total:1});
  });
  it("merges independent lines only with the exact shared preimage and unique boundaries",()=>{
    const v=fixture(),before="def step(x):\n  a = x\n  b = 3\n  return a+b";
    Object.assign(v.file.links[0].code,{end:4,snippet:before});
    const packet={file:"code/test.py",card:"r",linkId:"l",paper:"papers/p.pdf",quote:"noise",before,after:before.replace("b = 3","b = 4")};
    const disk=before.replace("a = x","a = x*x");
    expect(applyHunks(disk,[packet],v)).toBe(disk.replace("b = 3","b = 4"));
    expect(()=>applyHunks(disk,[packet],v,false)).toThrow();
    expect(()=>applyHunks(disk.replace("b = 3","b = 5"),[packet],v)).toThrow();
    expect(()=>applyHunks(disk+"\n  return a+b",[packet],v)).toThrow();
    expect(()=>applyHunks(disk,[{...packet,after:packet.after+"\n  pass"}],v)).toThrow();
  });
  it("retains unchanged code around a reviewed parameter even for manually pasted packets",()=>{
    const v=fixture();
    Object.assign(v.file.links[0].code,{startColumn:5,endColumn:10,symbol:"steps",snippet:"steps"});
    const before="x = steps + 1";
    const packet={file:"code/test.py",card:"r",linkId:"l",paper:"papers/p.pdf",quote:"noise",before,after:"x = count + 1"};
    expect(applyHunks(before,[packet],v)).toBe("x = count + 1");
    expect(()=>applyHunks(before,[{...packet,after:"x = count + 2"}],v)).toThrow();
    expect(()=>applyHunks(before,[{...packet,after:"x = count\nextra + 1"}],v)).toThrow();
    const moved="    "+before;
    expect(applyHunks(moved,[{...packet,before:moved,after:"    "+packet.after}],v)).toBe("    x = count + 1");
    expect(()=>applyHunks(moved,[{...packet,before:moved,after:packet.after}],v)).toThrow();
  });

  it("composes disjoint parameter edits in either order without losing surrounding text",()=>{
    const v=fixture(),before="score = alpha + beta";
    const one=v.file.links[0];
    Object.assign(one.code,{startColumn:9,endColumn:14,symbol:"alpha",snippet:"alpha"});
    const two={...one,id:"other",code:{...one.code,startColumn:17,endColumn:21,symbol:"beta",snippet:"beta"}};
    v.file.links.push(two);
    const a={file:"code/test.py",card:"r",linkId:"l",paper:"papers/p.pdf",quote:"noise",before,after:"score = a + beta"};
    const b={...a,linkId:two.id,after:"score = alpha + weight"};
    for(const order of [[a,b],[b,a]]){
      expect(applyHunks(before+"\r\n",order,v)).toBe("score = a + weight\r\n");
      expect(applyHunks("# moved\n"+before,order,v,false)).toBe("# moved\nscore = a + weight");
    }
    expect(()=>applyHunks(before,[a,{...b,after:"score = alpha - weight"}],v)).toThrow(/选区外/);
    Object.assign(two.code,{startColumn:9,endColumn:14,symbol:"alpha",snippet:"alpha"});
    expect(()=>applyHunks(before,[a,{...a,linkId:two.id}],v)).toThrow(/重叠/);
    Object.assign(two.code,{startColumn:undefined,endColumn:undefined,symbol:"score",snippet:before});
    expect(()=>applyHunks(before,[a,b],v)).toThrow(/重叠/);
  });

  it("reviews only the current associated code and preserves unrelated changes",()=>{
    const v=fixture();
    const raw={format:"heron-draft-v1",purpose:"p",evidence:"e",changes:[{file:"code/test.py",card:"r",linkId:"l",paper:"papers/p.pdf",quote:"noise",before:"x = a()",after:"x = 2"}]};
    const packet=parseProposal(JSON.stringify(raw),v);
    expect(applyHunks("# edit\r\nx = a()\r\n",packet.changes,v)).toBe("# edit\r\nx = 2\r\n");
    expect(()=>applyHunks("x = 4",packet.changes,v)).toThrow();
    expect(()=>applyHunks("x = a()\nx = a()",packet.changes,v)).toThrow();
    raw.changes[0].file="../outside.py";
    expect(()=>parseProposal(JSON.stringify(raw),v)).toThrow();
    v.file.links[0].review="draft";
    expect(()=>parseProposal(JSON.stringify(packet),v)).toThrow();
  });
});
describe("document references",()=>{
  const ref:Reference={id:"r",type:"card",text:"first",title:"Card",version:"1",path:"paper.pdf"};
  it("round trips blocks and rejects duplicate or silently removed references",()=>{
    const b=paragraph("first",ref), all=[b,paragraph("second\n")];
    const raw=asMarkdown(all);
    expect(parseBlocks(raw,all)).toEqual(all);
    expect(asMarkdown(all,true)).not.toContain("heron:");
    expect(()=>parseBlocks(raw+raw,all)).toThrow();
    expect(()=>parseBlocks("rewritten",all)).toThrow();
    expect(()=>draftPath("../x")).toThrow();
  });
  it("never silently syncs personal rewrites",()=>{
    const b=paragraph("first",ref), latest={...ref,text:"updated"};
    expect(updateSource(b,latest)).toBe("review");
    b.policy="sync";
    expect(updateSource(b,latest)).toBe("sync");
    b.text="mine";
    expect(updateSource(b,latest)).toBe("review");
    b.policy="pin";
    expect(updateSource(b,latest)).toBe("keep");
  });
  it("writes immutable sidecars before guarded Markdown and changes metadata independently",async()=>{
    const applyAgentChange=vi.fn(async (..._args:unknown[])=>({}));
    const bridge={applyAgentChange} as unknown as Bridge;
    const path=draftPath("test"), b=paragraph("first",ref);
    const a=await saveWriting(bridge,"root",path,null,[b]);
    b.policy="pin";
    const c=await saveWriting(bridge,"root",path,a,[b]);
    expect(citationPath(path,a)).not.toBe(citationPath(path,c));
    expect(applyAgentChange.mock.calls[0].slice(0,3)).toEqual(["root",citationPath(path,a),null]);
    expect(applyAgentChange.mock.calls[3]).toEqual(["root",path,a,c]);
  });
});
