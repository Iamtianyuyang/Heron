import {describe,it,expect,vi} from "vitest";
import {copyPaper} from "../knowledgeTransfer";
import {DirectoryLibrary,activateLocation,resetDamagedLocation,decodeIndex,locations,originalBytes,parseCatalog,type Catalog} from "../knowledgeLibrary";
import {digest,toBase64} from "../researchBytes";
import type {Bridge,LibraryIndex} from "../types";
import type {Paper} from "../paperLibrary";

const bytes=new TextEncoder().encode("%PDF-1.7 file").buffer;
const id="1".repeat(64);
const setup=async()=>{
  const hash=await digest(bytes);
  const p:Paper={id:hash,name:"file.pdf",favorite:false,title:"Title",pages:4,page:1,edition:"v1",authors:"W",
    added:"2026-12-14",cards:[],category:"",tags:"",candidates:[]};
  const body:Catalog={identity:id,version:1,papers:[p],changes:[],notes:{}};
  const content=JSON.stringify(body);
  const entry:LibraryIndex={version:await digest(new TextEncoder().encode(content).buffer),id,path:"D:/local",content};
  const api={
    readKnowledgeLibrary:vi.fn(async()=>entry),
    writeKnowledgeLibrary:vi.fn(async()=>true),
    readKnowledgePdf:vi.fn(async()=>toBase64(bytes)),
    putKnowledgePdf:vi.fn(async()=>{}),
    readOriginalPdf:vi.fn(async()=>toBase64(bytes))
  } as unknown as Bridge;
  return {p,body,entry,api,library:new DirectoryLibrary(api,id)};
};
describe("local knowledge directory",()=>{
  it("validates version, index shape and unique paper keys",async()=>{
    const {p,body,entry}=await setup();
    expect(await decodeIndex(entry)).toEqual(body);
    await expect(decodeIndex({...entry,version:"wrong"})).rejects.toThrow();
    for(const changed of [{version:2},{papers:[p,p]},{papers:[{...p,cards:[null]}]},
      {papers:[{...p,id:"../a.pdf"}]},{notes:{x:{}}},{papers:[{...p,scope:{x:true}}]},
      {papers:[{...p,original:"C:/no.pdf"}]}]){
      expect(()=>parseCatalog(JSON.stringify({...body,...changed}))).toThrow();
    }
  });
  it("checks versions, ignores page-only differences and writes related editions as one change",async()=>{
    const {api,library,p,entry}=await setup();
    expect(await library.putEditions([{...p,title:"stale"}],[p],[])).toBe(false);
    expect(api.writeKnowledgeLibrary).not.toHaveBeenCalled();
    const change={paper:p.id,card:"a",time:"2026-12-14",action:"编辑"};
    expect(await library.putEditions([{...p,page:2}],[{...p,title:"new"}],[change])).toBe(true);
    expect(api.writeKnowledgeLibrary).toHaveBeenCalledTimes(1);
    const args=vi.mocked(api.writeKnowledgeLibrary!).mock.calls[0];
    expect(args.slice(0,2)).toEqual([id,entry.version]);
    expect(parseCatalog(args[2])).toMatchObject({changes:[change],papers:[{title:"new"}]});
  });
  it("compares standalone notes and verifies bytes before accepting any PDF",async()=>{
    const {api,library,p}=await setup();
    const note={text:"note",terms:[],title:"One"};
    expect(await library.update("note",p.id,note,existing=>existing!=null)).toBe(false);
    expect(await library.update("note",p.id,note,existing=>existing==null)).toBe(true);
    expect(await library.bytes(p.id)).toEqual(bytes);
    await expect(library.stage(id,bytes)).rejects.toThrow();
    expect(api.putKnowledgePdf).not.toHaveBeenCalled();
    expect(await originalBytes(api,id,p.id)).toEqual(bytes);
    await expect(originalBytes(api,id,id)).rejects.toThrow();
  });
  it("never carries over project paths or broadens private grants",async()=>{
    const {p}=await setup();
    const source={...p,scope:{private:[],approved:["secret/root"]}};
    expect(copyPaper(source).scope).toEqual({private:[],approved:[]});
    expect(source.scope.approved).toEqual(["secret/root"]);
    expect(copyPaper(p).scope).toBeUndefined();
  });
  it("requires recovery of damaged preferences and preserves the original",()=>{
    const key="heron.knowledge.directories.v1";
    const before=window.localStorage.getItem(key);
    window.localStorage.setItem(key,"{");
    try{
      expect(locations).toThrow();
      expect(()=>activateLocation(null,"")).toThrow();
      resetDamagedLocation();
      expect(locations().active).toBe("");
      const backup=Object.keys(window.localStorage).find(k=>k.startsWith(key+".backup."));
      expect(backup&&window.localStorage.getItem(backup)).toBe("{");
      expect(resetDamagedLocation).toThrow();
    }finally{
      if(before===null)window.localStorage.removeItem(key);
      else window.localStorage.setItem(key,before);
    }
  });
  it("persists just the enrolled id and label and refuses stale switches",async()=>{
    const {entry}=await setup();
    const old=locations();
    activateLocation(entry,old.active);
    expect(locations().recent[0]).toEqual({path:entry.path,id:entry.id});
    expect(()=>activateLocation(null,"wrong")).toThrow();
    activateLocation(null,id);
    expect(locations().active).toBe("");
  });
});

