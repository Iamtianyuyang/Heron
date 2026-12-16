import { it,expect,vi } from "vitest";
import type { Revision } from "../researchHistory";
import { localResearch } from "../researchStore";
import { activeTask,buildTaskPrompt,inbox,parseTaskGroups,newTask,reviseBook,storeTask,taskSources } from "../researchTasks";
import { extractPacket } from "../../composables/useResearchAgent";
import { asPatch,sourceChanges } from "../sourceChanges";
import { updateSource } from "../writing";

function row(id:string):Revision{
 return {id,kind:"save",status:"saved",date:"2026-01-01",paper:"p.pdf",line:3,path:"a.py",
  git:{branch:"main",revision:"1",dirty:false},before:"private\na\nb\nend",after:"private\nc\nd\nend"};
}
const task=()=>({...newTask("p.pdf"),title:"研究反向采样"});
it("keeps the save ledger separate from confirmed records and the active task",()=>{
 const t=task();
 const start=reviseBook(undefined,t,[],true);
 expect(activeTask(start)?.id).toBe(t.id);
 expect(taskSources(start)).toEqual([]);
 const change={...row("1"),task:t.id};
 expect(inbox(t,[change,row("2")])).toEqual([change]);
 const done=reviseBook(start,{...t,rows:["1"],notes:"尚待验证"},[change],true);
 expect(inbox(done.items[0],[change])).toEqual([]);
 expect(start.items[0].rows).toEqual([]);
 expect(change.after).toContain("d");
 const ref=taskSources(done)[0];
 expect(ref.text).toContain("尚待验证");
 expect(ref.text).not.toContain("结论");
 expect(ref.text).not.toContain("private");
 const next=reviseBook(done,{...done.items[0],conclusion:"计算核对完成"},[change],false);
 expect(activeTask(next)).toBeUndefined();
 expect(updateSource({id:"paragraph",policy:"review",ref,text:"edited"},taskSources(next)[0])).toBe("review");
 expect(taskSources(done)[0].text).not.toContain("计算核对完成");
});
it("does not claim pending, failed, missing, duplicated or no-op edits",()=>{
 const t={...task(),rows:["1"]};
 const a=row("1");
 for(const bad of [[],[{...a,id:"2"}],[{...a,status:"failed" as const}],[{...a,status:"pending" as const}],
   [{...a,kind:"snapshot" as const}],[{...a,after:a.before}]]){
  expect(()=>reviseBook(undefined,t,bad,true)).toThrow();
 }
 expect(()=>reviseBook(undefined,{...t,rows:["1","1"]},[a],true)).toThrow();
 expect(()=>reviseBook(undefined,task(),[],false)).toThrow();
});
it("blocks stale task writes and scopes the transaction to a project",async()=>{
 const first=reviseBook(undefined,task(),[],true);
 const spy=vi.spyOn(localResearch,"putIfCurrent").mockResolvedValueOnce(false);
 try {
  await expect(storeTask("r",undefined,first)).rejects.toThrow("其他窗口");
  expect(spy).toHaveBeenCalledWith("study",["research-tasks","r"],undefined,first);
 }finally{spy.mockRestore();}
});
it("previews only checked change spans, omitting private notes and untouched leading lines",()=>{
 const a={...row("a"),reason:"my private rationale",after:"private\n"+("x".repeat(1400))+"\nend"};
 const prompt=buildTaskPrompt([a]);
 expect(prompt).toContain('"truncated": true');
 expect(prompt).not.toContain("private");
 expect(asPatch(sourceChanges(row("1").before,row("1").after))).toBe("-a\n-b\n+c\n+d");
 expect(()=>buildTaskPrompt([])).toThrow();
 expect(()=>buildTaskPrompt(Array(41).fill(a))).toThrow();
});
it("parses study replies only in the right channel and rejects foreign or duplicate membership",()=>{
 const g={title:" 起点 ",summary:"变量改变",ids:["a"],conclusion:"already verified"};
 const packet=(groups:unknown[])=>JSON.stringify({format:"heron-study-v1",groups});
 const allowed=[row("a"),row("b")];
 expect(extractPacket(packet([g]))).toBe("");
 expect(extractPacket(packet([g]),true)).toBe(packet([g]));
 expect(extractPacket('{"format":"heron-draft-v1"}',true)).toBe("");
 expect(parseTaskGroups(packet([g]),allowed)).toEqual([{title:"起点",summary:g.summary,ids:["a"]}]);
 for(const invalid of [[],[g,g],[{...g,ids:[]}],[{...g,title:""}],[{...g,ids:["missing"]}],[null]]){
  expect(()=>parseTaskGroups(packet(invalid),allowed)).toThrow();
 }
});
