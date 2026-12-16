import { describe, it, expect, vi, afterEach } from "vitest";
import { ref } from "vue";
import { excludedRoots, groupSources, scopes, type SourceCopy } from "../sourceScope";
import { startPreference,readingPreferences } from "../readingPreferences";
import { useRepositoryShelf } from "../../composables/useRepositoryShelf";
import { localResearch } from "../researchStore";
import type { Paper } from "../paperLibrary";
import type { WorkspaceApi } from "../../composables/useWorkspace";
import type { Bridge } from "../types";

const copies:SourceCopy[]=["论文基准","参考实现","改进分支","依赖仓库","当前实现"].map((role,i)=>({
  role,path:"code/copy"+i, imported:"test",revision:"b".repeat(40),
}));
afterEach(()=>{vi.restoreAllMocks();vi.unstubAllGlobals();});

describe("repository choices",()=>{
  it("preserves complete directory boundaries and original candidate indices",()=>{
    const roots=excludedRoots(copies,scopes[0]);
    expect(roots).toEqual(["code/copy1","code/copy2","code/copy3"]);
    expect(excludedRoots(copies,scopes[1])).toContain("code/copy0");
    expect(excludedRoots(copies,scopes[2])).toEqual([]);
    const entries=["copy1/a.py","copy11/b.py","copy1/c.py","base.py","copy4/x.py"].map(file=>({file:"code/"+file}));
    const groups=groupSources(entries,copies,roots);
    expect(groups.map(group=>[group.outside,group.indices])).toEqual([[true,[0,2]],[false,[1,3]],[false,[4]]]);
  });
  it("keeps two SHA pins, records tag provenance and retries only the failed copy",async()=>{
    const saved=new Map<string,unknown>();
    vi.spyOn(localResearch,"get").mockImplementation(async<T>(_:string,key:IDBValidKey)=>saved.get(JSON.stringify(key)) as T|undefined);
    vi.spyOn(localResearch,"put").mockImplementation(async(_,key,val)=>{
      saved.set(JSON.stringify(key),val);return key;
    });
    const p={id:"p",candidates:[]} as unknown as Paper;
    saved.set(JSON.stringify(p.id),JSON.parse(JSON.stringify(p)));
    vi.spyOn(localResearch,"putIfCurrent").mockImplementation(async(_,key,before,value) => {
      const id=JSON.stringify(key);
      if (JSON.stringify(saved.get(id))!==JSON.stringify(before)) return false;
      saved.set(id,JSON.parse(JSON.stringify(value)));
      return true;
    });
    const notice=ref("");
    const latest="1".repeat(40), release="2".repeat(40);
    const data={repository:{full_name:"team/model",default_branch:"main"},
      commits:[{sha:latest,commit:{message:"update"}}],tags:[{name:"v1",commit:{sha:release}}]};
    const download=vi.fn().mockResolvedValueOnce(["code/a",3,0]).mockRejectedValueOnce(new Error("offline")).mockResolvedValueOnce(["code/b",2,1]);
    const refresh=vi.fn();
    const shelf=useRepositoryShelf({lookupResearch:async()=>JSON.stringify(data),importSourceCommit:download} as unknown as Bridge,
      {state:{project:{root:"test"}},refresh} as unknown as WorkspaceApi,ref(p),notice);
    await shelf.inspectRepo("team/model");
    expect(shelf.chosenCommit.value).toBe("");
    for (const choice of ["1","0"]) {
      shelf.chosenRef.value=choice;shelf.selectVersion();await shelf.rememberRepo();
    }
    expect(p.repos?.[0]).toMatchObject({tag:"v1",revision:release});
    expect(p.repos?.[1]).toMatchObject({branch:"main",revision:latest});
    await shelf.importRepos();
    expect(shelf.pending.value).toHaveLength(1);
    expect(shelf.outcomes.value.join(" ")).toContain("offline");
    await shelf.importRepos();
    expect(download.mock.calls.map(c=>c[2])).toEqual([release,latest,latest]);
    expect(refresh).toHaveBeenCalledTimes(2);
    expect(await shelf.imports("test")).toHaveLength(2);
    expect(await shelf.imports("other")).toHaveLength(0);
    const original=JSON.stringify(p.repos);
    saved.set(JSON.stringify(p.id),{...p,title:"Updated elsewhere"});
    await expect(shelf.rememberRepo()).rejects.toThrow("另一处已更新");
    expect(JSON.stringify(p.repos)).toBe(original);
  });
  it("keeps startup settings and scroll locks per project",()=>{
    const items=new Map([["heron.startMode:a","pinned"],["heron.reading.options:a",JSON.stringify({locked:true,scroll:"both"})]]);
    vi.stubGlobal("localStorage",{getItem:(k:string)=>items.get(k)??null});
    expect(startPreference("a")).toBe("pinned");
    expect(startPreference("b")).toBe("resume");
    expect(readingPreferences("a")).toMatchObject({locked:true,scroll:"both"});
    expect(readingPreferences("b")).toMatchObject({locked:false,scroll:"independent"});
    items.set("heron.startMode:a","unknown");
    expect(startPreference("a")).toBe("resume");
  });
});

