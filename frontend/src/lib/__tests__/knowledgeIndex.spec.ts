import {beforeEach,describe,expect,it,vi} from "vitest";
import {rankMaterials,localRanker,type Ranker} from "../knowledgeIndex";
import {localResearch} from "../researchStore";
import {preferences,modelPrompt} from "../aiPreferences";
import type {Choice} from "../knowledgeAccess";
import type {Bridge} from "../types";

const db=vi.hoisted(()=>new Map<string,string>());
vi.mock("../researchStore",()=>({localResearch:{
  put:vi.fn(async(_table,key,value)=>{db.set(JSON.stringify(key),JSON.stringify(value));}),
  get:vi.fn(async(_table,key)=>JSON.parse(db.get(JSON.stringify(key))??"null")),
}}));
const model={name:"local",digest:"a".repeat(64)};
const vector:Ranker={kind:"embedding",model};
const external:Ranker={kind:"openai",session:"isolated-synthetic-session"};
const example=(n:number)=>Array.from({length:n},(_,i)=>({
  title:"title"+i,text:"private "+i,id:"r"+i,source:"hidden paper",paper:"file.pdf",related:[]
} as Choice));
const settings=()=>({root:"a",location:"lib",cache:true,check:vi.fn(async()=>{}),progress:vi.fn()});

describe("one project, independent model processing",()=>{
  beforeEach(()=>{db.clear();vi.clearAllMocks();});
  it("chooses an explicit local method and ignores invalid providers",async()=>{
    const p=preferences();
    expect(Object.keys(p.features)).toHaveLength(7);
    expect(p.features.semantic.provider).toBe("ollama");
    expect(p.cache).toBe(false);
    p.features.writing.provider="openai";
    expect(preferences(p).features.writing.enabled).toBe(false);
    expect(()=>modelPrompt("paper","z".repeat(20000),"")).toThrow();
    const action=vi.fn().mockResolvedValueOnce('{"completion":true}').mockResolvedValueOnce('{"embedding":true}').mockResolvedValueOnce('{}');
    const api={lookupResearch:action} as unknown as Bridge;
    expect((await localRanker(api,model)).kind).toBe("relevance");
    expect((await localRanker(api,model)).kind).toBe("embedding");
    await expect(localRanker(api,model)).rejects.toThrow();
  });
  it("reuses only matching digests and never caches plaintext or queries",async()=>{
    const remote=vi.fn(async(_root,_session,items:string[])=>JSON.stringify(items.map(t=>t.startsWith("title0")?[1,0]:[0,1])));
    const api={externalEmbeddings:remote} as unknown as Bridge;
    const o=settings();
    const cards=example(2);
    const ordered=await rankMaterials(api,external,"sensitive query",cards,o);
    expect(ordered[0].title).toBe("title1");
    expect(remote).toHaveBeenCalledWith("a",external.session,["sensitive query","title0\nprivate 0","title1\nprivate 1"]);
    expect(JSON.stringify(Array.from(db))).not.toMatch(/private|hidden|title|sensitive query|session|\.pdf/);
    await rankMaterials(api,external,"new",cards,o);
    expect(remote.mock.calls[1][2]).toEqual(["new"]);
    cards[0].text="changed";
    await rankMaterials(api,external,"next",cards,o);
    expect(remote.mock.calls[2][2]).toEqual(["next","title0\nchanged"]);
    await rankMaterials(api,external,"new",cards,{...o,location:"different"});
    expect(remote.mock.calls[3][2]).toHaveLength(3);
    await rankMaterials(api,external,"new",cards,{...o,root:"different"});
    expect(remote.mock.calls[4][2]).toHaveLength(3);
  });
  it("halts between batches, rejects incomplete results and leaves the index untouched",async()=>{
    const service=vi.fn(async(raw:string)=>{
      const {input}=JSON.parse(raw.slice("local-ai:vectors:".length));
      return JSON.stringify(input.map(()=>[0,1]));
    });
    const api={lookupResearch:service} as unknown as Bridge;
    const o=settings();
    o.check.mockResolvedValueOnce(undefined).mockRejectedValueOnce(new Error("revoked"));
    await expect(rankMaterials(api,vector,"query",example(15),o)).rejects.toThrow(/revoked/);
    expect(service).toHaveBeenCalledTimes(1);
    for(const result of ["[[0,0],[1,0]]","[]","[[0,1],[1]]","[[0,1],null]"]){
      service.mockResolvedValueOnce(result);
      await expect(rankMaterials(api,vector,"query",example(1),settings())).rejects.toThrow();
    }
    expect(localResearch.put).not.toHaveBeenCalled();
  });
  it("keeps scoring local without sending private fields or silently truncating material",async()=>{
    const service=vi.fn(async()=>"[0.1,0.95]");
    const api={lookupResearch:service} as unknown as Bridge;
    const source={kind:"relevance",model} as const;
    const cards=example(2);
    expect((await rankMaterials(api,source,"query",cards,settings()))[0].id).toEqual("r1");
    expect(JSON.stringify(service.mock.calls)).not.toMatch(/hidden|file.pdf/);
    cards[1].text="文".repeat(2200);
    await expect(rankMaterials(api,source,"query",cards,settings())).rejects.toThrow();
    expect(service).toHaveBeenCalledTimes(1);
    expect(localResearch.put).not.toHaveBeenCalled();
  });
});

