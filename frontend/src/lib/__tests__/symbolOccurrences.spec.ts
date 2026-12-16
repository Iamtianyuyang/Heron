// @vitest-environment jsdom
import {it,expect,vi} from "vitest";
import {termOffsets} from "../symbolUsage";
import {currentSelection,scanPaper,occurrenceRange,scanSources,sourceHits} from "../symbolOccurrences";
import type {ProjectInfo} from "../types";

it("counts whole tokens, preserving UTF-16 columns and exact CRLF line numbers",()=>{
  expect(Array.from(termOffsets("𝛽 + 𝛽₀ / 𝛽","𝛽"))).toEqual([0,11]);
  expect([...sourceHits("f.py","temp\t=\ttime\r\n𝛽 = t + t\r","t","x")].map(r=>r.selection))
    .toEqual([6,10].map(i=>({path:"f.py",text:"t",startLine:2,endLine:2,startColumn:i,endColumn:i+1})));
});
it("does not reuse a location from different PDF bytes or a changed page",()=>{
  const root=document.createElement("div");
  root.className="pdf-reader";
  root.dataset.textReady="true";root.dataset.digest="a";
  root.innerHTML='<div class="pdf-pages"><div class="pdf-page"></div><div class="pdf-page"><div class="pdf-text"><span>  t0    +   t </span><span> + t</span></div></div></div>';
  const pages=root.firstElementChild as HTMLElement;
  const {hits,total,readable}=scanPaper(pages,"t");
  expect(hits.map(h=>h.page)).toEqual([2,2]);
  expect([total,readable]).toEqual([2,1]);
  expect(occurrenceRange(pages,hits[0])?.toString()).toBe("t");
  expect(occurrenceRange(pages,hits[0])?.startOffset).toBe(12);
  root.dataset.digest="b";expect(occurrenceRange(pages,hits[1])).toBeUndefined();
  root.dataset.digest="a";
  root.querySelector("span")!.textContent="before + t";
  expect(occurrenceRange(pages,hits[1])).toBeUndefined();
});
it("supports Markdown and limits frequent hits without changing the document",()=>{
  const el=document.createElement("section");
  el.className="doc-markdown";
  el.innerHTML="<i>t</i> + t + t";
  const report=scanPaper(el,"t",2);
  expect(report.truncated).toBe(true);
  expect(occurrenceRange(el,report.hits[1])?.toString()).toBe("t");
  expect(el.innerHTML).toBe("<i>t</i> + t + t");
});
function fixture(){
  const project={root:"r",codeRoots:["src"]} as ProjectInfo;
  const files=["outside.py","src/a.py","src/b.py","src/notes.md","src/.secret.py","src/working.py","src/huge.py"];
  const readProjectFile=vi.fn(async(path:string)=>({path,content:"return t"}));
  const bridge={getOpenProject:vi.fn(async()=>project),readProjectFile,
    getProjectTree:async()=>({truncated:true,entries:files.map(path=>({kind:"file" as const,path,size:path==="src/huge.py"?1048577:8}))})};
  const dirty=(p:string)=>p==="src/working.py";
  return {project,bridge,readProjectFile,dirty};
}
it("skips working copies and non-source paths, flags limits, checks freshness before jumping",async()=>{
  const {project,bridge,readProjectFile,dirty}=fixture();
  const result=await scanSources(bridge,project,"t",dirty,()=>true,vi.fn(),["src/b.py"]);
  expect(readProjectFile.mock.calls.map(row=>row[0])).toEqual(["src/b.py","src/a.py"]);
  expect(result).toMatchObject({omitted:2,examined:2,treeLimited:true,truncated:false});
  const hit=result.hits[0];
  expect((await currentSelection(bridge,"r",hit,dirty))?.startColumn).toBe(8);
  readProjectFile.mockResolvedValueOnce({path:"src/b.py",content:"return u"});
  expect(await currentSelection(bridge,"r",hit,dirty)).toBeUndefined();
  expect(await currentSelection(bridge,"r",hit,()=>true)).toBeUndefined();
  expect(await currentSelection(bridge,"s",hit,dirty)).toBeUndefined();
});
it("does not continue after cancellation or switching a project",async()=>{
  const {project,bridge,readProjectFile,dirty}=fixture();
  await expect(scanSources(bridge,project,"t",dirty,()=>false,vi.fn())).rejects.toThrow("取消");
  bridge.getOpenProject.mockResolvedValueOnce(project).mockResolvedValue({...project,root:"s"});
  await expect(scanSources(bridge,project,"t",dirty,()=>true,vi.fn())).rejects.toThrow("项目");
  expect(readProjectFile).not.toHaveBeenCalled();
});
