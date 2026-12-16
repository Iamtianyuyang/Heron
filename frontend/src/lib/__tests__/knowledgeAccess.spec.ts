import {describe,expect,it} from "vitest";
import {allowed,lookup,materials,materialVersion,selectedRows,type DirectoryGrant} from "../knowledgeAccess";
import type {Paper} from "../paperLibrary";
import type {TheoryRegion} from "../types";
const card=(id:string,label:string,parentId?:string)=>({id,label,summary:"笔记"+id,parentId,review:"confirmed",muted:false,
  theory:{start:{text:"source-" + id}}} as unknown as TheoryRegion);
const paper=(id:string,cards:TheoryRegion[],scope:Record<string,string[]>)=>({id,title:"sensitive title",cards,scope} as unknown as Paper);
const library=()=>[
  paper("v1",[card("outer","Algorithm ２"),card("child","posterior","outer"),card("other","invisible","outer"),card("ask","check first")],
    {outer:["root"],child:["root"],other:["another"]}),
  {...paper("v2",[card("copy","算法译文"),card("secret","invisible source"),{...card("x","muted"),muted:true}],
    {copy:["root"],secret:[],x:["root"]}),origins:{copy:{paper:"v1",card:"outer",shared:true,version:"1",checked:"today"}}}
];
describe("independent MCP knowledge grants",()=>{
  it("limits directory search to confirmed explicit project shares and keeps manually eligible cards separate",()=>{
    const papers=library();
    const rows=materials(papers,"root","directory");
    expect(rows.map(r=>r.title)).toEqual(["Algorithm ２","posterior","算法译文"]);
    expect(materials(papers,"root","manual").map(r=>r.title)).toContain("check first");
    expect(materials(papers,"unknown","directory")).toHaveLength(0);
    expect(materials(papers,"","manual")).toHaveLength(0);
    expect(lookup(rows,{method:"related",text:"Algorithm 2"}).map(r=>r.title)).toEqual(["posterior","算法译文","Algorithm ２"]);
    for(const text of ["sensitive","source-outer","invisible","check first","muted","root"])
      expect(lookup(rows,{method:"related",text})).toEqual([]);
    expect(selectedRows(rows,[rows[0].id])).toEqual([{title:"Algorithm ２",text:"笔记outer"}]);
    expect(()=>selectedRows(rows,["missing"])).toThrow();
    expect(()=>selectedRows(rows,[rows[0].id,rows[0].id])).toThrow();
  });
  it("binds to the same library, client, session, catalog and lifetime",async()=>{
    const papers=library();
    const version=()=>materialVersion(materials(papers,"root","directory"));
    const original=await version();
    const grant:DirectoryGrant={location:"A",fingerprint:"client",session:"session",address:"pair",version:original,
      expires:1000,count:3,label:"local"};
    const check=(v:string,g=grant)=>allowed(g,"A","session","client","pair",v,950);
    papers[0].page=3;
    expect(check(await version())).toBe(true);
    for(const change of [{fingerprint:""}, {location:"B"}, {session:"new"}, {address:"another"},
      {expires:950},{version:"now"},{count:0}])expect(check(original,{...grant,...change})).toBe(false);
    papers[0].cards[1].summary="changed";
    expect(check(await version())).toBe(false);
    papers[0].cards[1].summary="笔记child";
    papers[0].scope!.outer=[];
    expect(check(await version())).toBe(false);
  });
});

