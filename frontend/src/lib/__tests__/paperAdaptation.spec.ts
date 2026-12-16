import { it,expect } from "vitest";
import type { TheoryLink,TheoryLinksView,TheoryRegion } from "../types";
import type { Paper } from "../paperLibrary";
import {adaptationKey,attachAdaptation,identifyPrior,libraryLocation,replaceImplementation} from "../paperAdaptation";
const old="1".repeat(64),digest="2".repeat(64);
const card=(id:string,d:string)=>({id,review:"confirmed",muted:false,
  theory:{path:libraryLocation(d),start:{hash:id},end:{hash:id},heading:[]}} as unknown as TheoryRegion);
const now=card("now",digest),prior=card("before",old);
const source="# heading\r\ndef f(x):\r\n    return 2*x\r\n# footer\r\n";
const link={id:"ln",regionId:prior.id,review:"confirmed",muted:false,role:"implements",
  theory:{path:prior.theory.path},code:{path:"code/f.py",start:2,end:3,hash:"h",snippet:"def f(x):\n    return 2*x"}} as TheoryLink;
const view={warnings:[],skippedRecords:0,file:{schema:3,regions:[now,prior],links:[link]}} as unknown as TheoryLinksView;
const first={id:old,cards:[prior]} as Paper;
const second={id:digest,cards:[now],origins:{now:{card:"before",paper:old,version:"first"}}} as unknown as Paper;
const reference=()=>identifyPrior("r",view,now,second,first)!;
it("only offers previous implementations confirmed inside this project with both cards permitted",()=>{
 expect(reference().links).toEqual([link]);
 expect(identifyPrior("r",view,now,second,{...first,scope:{before:[]}})).toBeUndefined();
 expect(identifyPrior("r",view,now,{...second,scope:{now:["other"]}},first)).toBeUndefined();
 expect(identifyPrior("r",{...view,file:{...view.file,regions:[now]}},now,second,first)).toBeUndefined();
 expect(identifyPrior("r",{...view,file:{...view.file,links:[{...link,muted:true}]}},now,second,first)).toBeUndefined();
 expect(identifyPrior("r",view,card("now",old),second,first)).toBeUndefined();
 expect(adaptationKey("a",reference(),link)).not.toEqual(adaptationKey("b",reference(),link));
});
it("keeps surrounding code and CRLF unchanged and permits exact shifts only",()=>{
 const draft="def f(x):\n    y=3*x\n    return y";
 const copy=replaceImplementation("# extra\r\n"+source,link,draft);
 expect(copy).toMatchObject({start:3,end:5,source:"# extra\r\n# heading\r\ndef f(x):\r\n    y=3*x\r\n    return y\r\n# footer\r\n"});
 expect(()=>replaceImplementation(source.replace("2*x","5*x"),link,draft)).toThrow();
 expect(()=>replaceImplementation(source,{...link,code:{...link.code,snippet:"def f(x):"}},draft)).toThrow();
 expect(()=>replaceImplementation(source.replace(/\r\n/,"\n"),link,draft)).toThrow();
 expect(()=>replaceImplementation(source,link,"x".repeat(4001))).toThrow();
});
it("preserves the rest of a line around a named variable and rejects multi-line substitutions",()=>{
 const symbol={...link,code:{...link.code,start:3,end:3,startColumn:14,endColumn:15,snippet:"x"}};
 const copy=replaceImplementation(source,symbol,"step");
 expect(copy).toMatchObject({source:source.replace("2*x","2*step"),startColumn:14,endColumn:18});
 expect(()=>replaceImplementation(source,symbol,"step\na")).toThrow();
});
it("requires an intact copy and current endpoints before adding a new independent link",async()=>{
 const text="def f(x):\n    return 3*x";
 const changed=replaceImplementation(source,link,text);
 const copy={path:"code/f2.py",start:changed.start,end:changed.end};
 const attach=(v= view,current=changed.source)=>attachAdaptation(v,reference(),link,copy,text,source,current);
 const next=await attach();
 expect(next.file.schema).toBe(4);
 expect(next.link).toMatchObject({regionId:"now",code:{path:copy.path,snippet:text}});
 expect(view.file.links).toHaveLength(1);
 expect(next.file.links[0]).toEqual(link);
 await expect(attach(view,changed.source+"# external edit")).rejects.toThrow();
 await expect(attach({...view,file:{...view.file,regions:[prior]}})).rejects.toThrow();
 await expect(attach({...view,file:{...view.file,links:[]}})).rejects.toThrow();
});
