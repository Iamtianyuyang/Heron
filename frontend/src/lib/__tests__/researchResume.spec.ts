import { it,expect,vi } from "vitest";
import type {Bridge,ProjectInfo,TheoryLinksFile} from "../types";
import {revision,resumeRange} from "../researchHistory";
import {snapshotDefault,snapshotTargets,recommendPosition,findMovedSource,restoredSelection,savedRange,chooseReturn,reviewResume} from "../researchResume";
const project={root:"root",codeRoots:["code"]} as ProjectInfo;
const path="code/raw.py";
const text=["# test", "def f(x):","    return g(x)","","def g(x):","    return 2*x"].join("\n");
const old=()=>({...revision(project,path,text,text,"p.pdf",3,"snapshot"),status:"saved" as const});
const region={id:"r",review:"confirmed",muted:false,theory:{path:"p.pdf"}};
const link={id:"a",role:"implements",muted:false,review:"confirmed",regionId:"r",
 code:{path,start:2,end:3,snippet:"def f(x):\n    return g(x)"}};
const file={regions:[region],links:[link]} as unknown as TheoryLinksFile;
it("chooses the changed function over the first wire of a shared card",()=>{
 const pair={...link,id:"b",code:{path,start:5,end:6,snippet:"def g(x):\n    return 2*x"}};
 const both={...file,links:[link,pair]} as unknown as TheoryLinksFile;
 const save={...old(),kind:"save" as const,card:"r",link:"b",line:6,range:{start:5,end:7},after:text.replace("2*x","3*x\n    # note")};
 const targets=snapshotTargets(both,"r",path,save.after,[save]);
 expect(targets.map(t=>[t.id,t.start,t.end])).toEqual([["a",2,3],["b",5,7]]);
 expect(snapshotDefault(targets,6,"a")).toBe("b");
 expect(snapshotDefault([...targets,{id:"nested",start:6,end:6}],6,"b")).toBe("");
 expect(snapshotDefault(targets,4,"a")).toBe("");
 expect(snapshotTargets(both,"r",path,save.after+"\n# newer",[save]).map(t=>t.id)).toEqual(["a"]);
 expect(snapshotTargets(both,"r",path,save.after,[{...save,status:"pending"}]).map(t=>t.id)).toEqual(["a"]);
});
it("suggests a uniquely related save only and prefers a manual pin",()=>{
 const row=old();
 const result=recommendPosition(row,file);
 expect(result).toMatchObject({card:"r",link:"a",path});
 expect(recommendPosition(row,{...file,links:[file.links[0],{...file.links[0],id:"other"}]})).toBeUndefined();
 expect(recommendPosition({...row,line:5},file)).toBeUndefined();
 expect(chooseReturn({card:"manual"},result)).toMatchObject({card:"manual"});
 expect(chooseReturn(undefined,result)).toMatchObject({card:"r",link:"a"});
 expect(chooseReturn(undefined,undefined)).toBeUndefined();
});
it("ties the suggestion to the edited span and includes newly inserted lines inside the function",()=>{
 const row=old();
 const after=text.replace("    return g(x)", "    y=g(x)\n    return y");
 expect(recommendPosition({...row,after,line:4},file)?.link).toBe("a");
 expect(savedRange(row.before,after,2,3)).toEqual({start:2,end:4});
 expect(recommendPosition({...row,after:after+"\n# other change"},file)).toBeUndefined();
 expect(recommendPosition({...row,after:text.replace("return 2*x","return 3*x")},file)).toBeUndefined();
 expect(recommendPosition({...row,after:text.replace("def f","\ndef f")},file)).toBeUndefined();
});
it("restores selection columns only on a matching relocated line and handles duplicates in unchanged files",()=>{
 const row={...old(),selection:{path,startLine:3,endLine:3,startColumn:12,endColumn:16,text:"g(x)"}};
 expect(restoredSelection(row,"code/new.py","\n"+text,2,3,3)).toMatchObject({path:"code/new.py",startLine:4,endLine:4,startColumn:12,endColumn:16});
 expect(restoredSelection(row,path,text.replace("g(x)","z(x)"),2,3,2)).toBeUndefined();
 expect(restoredSelection(row,path,text,5,6,5)).toBeUndefined();
 expect(resumeRange("a\nb\na\nb","a\nb\na\nb",3,4).line).toBe(3);
});
it("offers moved locations without guessing between identical files, untrusted directories, or incomplete scans",async()=>{
 const files:Record<string,string>={"code/new.py":text,"theory/raw.py":text};
 const bridge={getProjectTree:async()=>({entries:Object.keys(files).map(path=>({kind:"file",size:80,path})),truncated:false}),
  readProjectFile:async(path:string)=>({path,content:files[path]})} as unknown as Bridge;
 const moved=()=>findMovedSource(bridge,project,old(),2,3,()=>true);
 expect(await moved()).toMatchObject({unique:true,choices:[{path:"code/new.py",line:2}]});
 files["code/copy.py"]=text;
 expect(await moved()).toMatchObject({unique:false,choices:[{line:2},{line:2}]});
 files["code/copy.py"]="unrelated";
 files["code/new.py"]="# shifted\n"+text;
 expect(await moved()).toMatchObject({unique:false,choices:[{line:3}]});
 expect((await findMovedSource(bridge,project,old(),2,3,()=>false)).choices).toEqual([]);
});
it("shows a changed helper at its own lines and skips an unrelated change",async()=>{
 const inspect=vi.fn(async(_:string,source:string,start:number,end:number,_depth:number)=>[
  {level:0,name:"",start,end,fingerprint:"call"},
  {level:1,name:"g",start:5,end:6,fingerprint:source.includes("return 4*x")?"changed":"saved"}
 ]);
 const bridge={inspectImplementation:inspect} as unknown as Bridge;
 const row=old();
 const changed=await reviewResume(bridge,row,text.replace("return 2*x","return 4*x"),2,3);
 expect(changed.dependency).toMatchObject({name:"g",beforeLine:5,afterLine:5});
 expect(changed.dependency?.original).toContain("return 2*x");
 expect((await reviewResume(bridge,row,text+"\n# comment",2,3)).dependency).toBeUndefined();
 expect(inspect.mock.calls[0][4]).toBe(1);
});
