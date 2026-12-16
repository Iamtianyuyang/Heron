import {it, expect,vi} from "vitest";
import type {Bridge,ProjectInfo,ProjectSnapshot,TheoryLinksView} from "../types";
import type {Paper} from "../paperLibrary";
import {checkVersions,loadVersions,nextPages,projectFrameworks,type RepoVersion} from "../repositoryVersions";
import {dependencyType,describeProject,inspectCopy} from "../reproduction";
import {useRepositoryShelf} from "../../composables/useRepositoryShelf";
import type {WorkspaceApi} from "../../composables/useWorkspace";
import {ref} from "vue";

const a="a".repeat(40),b="b".repeat(40),c="c".repeat(40),hash="1".repeat(64),after="2".repeat(64);
const record=(revision=a,repo="team/repo",branch="main"):RepoVersion=>({url:"https://github.com/"+repo,
  branch,role:"论文基准",reason:"Appendix",revision});
const api=(lookupResearch:(query:string,offset:number)=>Promise<string>)=>({lookupResearch} as unknown as Bridge);
const version={repository:{full_name:"team/repo",default_branch:"main",size:72,description:"demo"},
  commits:[{sha:a,commit:{message:"v1"}}],tags:[{name:"v1",commit:{sha:a}}],
  branches:[{name:"dev",commit:{sha:c}}],readme:"Tested with TensorFlow and numpy"};
const mockPage=(sha:string)=>({sha,commit:{message:sha}});
it("loads pages by public identity while keeping the selected tag stable",async()=>{
  const values=Array.from({length:30},(_,i)=>mockPage(i.toString(16).padStart(40,"0")));
  const first={...version,commits:values};
  const bridge=api(async (query,index)=>{
    if(query==="github:team/repo")return JSON.stringify(first);
    expect(query).toBe("github-page:team/repo:commits");
    expect(index).toBe(2);
    return JSON.stringify([values[29],mockPage(b)]);
  });
  const shelf=useRepositoryShelf(bridge,{} as WorkspaceApi,ref<Paper>(),ref(""));
  await shelf.inspectRepo("team/repo");
  shelf.chosenRef.value="30";
  shelf.selectVersion();
  await shelf.pageVersions("commits");
  expect(shelf.versions.value[Number(shelf.chosenRef.value)]).toMatchObject({kind:"tag",name:"v1",sha:a});
  expect(shelf.chosenCommit.value).toBe(a);
  expect(shelf.pages.value.commits).toBe(0);
  expect(shelf.versions.value.length).toBe(33);
  expect(projectFrameworks(first)).toEqual(["TensorFlow","NumPy"]);
  expect(nextPages(first).branches).toBe(0);
});
it("does not infer version evidence from conflicting paper links",async()=>{
  const p={candidates:[a,b].map(revision=>({url:record().url,revision,page:1}))} as unknown as Paper;
  const notice=ref("");
  const shelf=useRepositoryShelf(api(async()=>JSON.stringify(version)),{} as WorkspaceApi,ref(p),notice);
  await shelf.inspectRepo("team/repo");
  expect(shelf.chosenCommit.value).toBe("");
  expect(notice.value).toContain("多个");
  shelf.selectLatest();
  expect(shelf.chosenCommit.value).toBe(a);
  expect(shelf.rationale.value).toContain("未核对");
});
it("refuses changes to a branch name across pages",async()=>{
  await expect(loadVersions(api(async()=>JSON.stringify([{name:"dev",commit:{sha:b}}])),version,"branches",2)).rejects.toThrow("变化");
  await expect(loadVersions(api(async()=>JSON.stringify([{name:"broken"}])),version,"tags",2)).rejects.toThrow("不完整");
});
it("shares one head per branch, reports partial results and never sends notes, paths or document names",async()=>{
  const seen:string[]=[];
  const bridge=api(async query=>{
    seen.push(query);
    if(query==="github-tip:team/repo:main")return JSON.stringify({sha:b});
    if(query==="github-tip:elsewhere/repo:main")throw new Error("unavailable");
    if(query==="github-diff:team/repo:"+a+":"+b)return JSON.stringify({
      status:"ahead",base_commit:{sha:a},head:b,ahead_by:1,behind_by:0,partial:true,
      files:[{filename:"code.py",additions:1,deletions:0,status:"modified",patch:"sensitive"}],
    });
    throw new Error("unexpected query");
  });
  const list=[record(),record(b),record(c,"elsewhere/repo"),record(a,"../not-allowed")];
  const before=JSON.stringify(list);
  const results=await checkVersions(bridge,list,()=>true);
  expect(results.map(r=>r.status)).toEqual(["ahead","identical",undefined,undefined]);
  expect(results[0].partial).toBe(true);
  expect(results[0].files?.[0]).not.toHaveProperty("patch");
  expect(results[2].error).toContain("unavailable");
  expect(seen).toEqual(["github-tip:team/repo:main","github-diff:team/repo:"+a+":"+b,"github-tip:elsewhere/repo:main"]);
  expect(JSON.stringify(list)).toBe(before);
});
it("stops before a second lookup and rejects a mismatched comparison base",async()=>{
  const call=vi.fn(async()=>JSON.stringify({sha:b}));
  const alive=()=>!call.mock.calls.length;
  expect(await checkVersions(api(call),[record(),record(b)],alive)).toEqual([]);
  expect(call).toHaveBeenCalledTimes(1);
  const r=await checkVersions(api(async q=>q.startsWith("github-tip:")?JSON.stringify({sha:b}):
    JSON.stringify({base_commit:{sha:c},head:b,status:"ahead",ahead_by:1,behind_by:0,files:[]})),[record()],()=>true);
  expect(r[0].error).toContain("比较");
  expect(r[0].status).toBeUndefined();
});
const copy={...record(),path:"code/original",imported:"yesterday",files:3,
  initial:[["python.py",hash],["requirements.txt",hash],["removed.rs",after]] as [string,string][]};
const files={"code/original/python.py":hash,"code/original/requirements.txt":after,
  "code/original/Cargo.lock":hash,"code/original/cache":"","code/original-2/ignored.py":hash};
it("distinguishes unknown baselines, edits, omissions, additions and sibling directories",()=>{
  const result=inspectCopy(copy,files);
  expect(result.content.map(r=>[r.path,r.state])).toEqual([["Cargo.lock","added"],["python.py","unchanged"],
    ["removed.rs","removed"],["requirements.txt","modified"]]);
  expect(result.changes).toBe(3);
  expect(inspectCopy({...copy,initial:undefined},files).changes).toBeUndefined();
  expect(inspectCopy({...copy,files:4},files).changes).toBeUndefined();
  expect(dependencyType("nested/lib/uv.lock")).toBe("lock");
  expect(dependencyType("sub/pyproject.toml")).toBe("declaration");
  expect(dependencyType("sub/README.md")).toBeUndefined();
});
it("limits cards to the matching paper and keeps note bodies out of exported data",async()=>{
  const paper={id:after} as Paper;
  const project={name:"local",root:"PRIVATE_ROOT"} as ProjectInfo;
  const inventory={files:{...files,"theory/links.yaml":hash,"papers/research.pdf":after,"theory/report.md":hash}} as unknown as ProjectSnapshot;
  const registry={path:"theory/links.yaml",exists:true,hash:"sha256:"+hash,warnings:[],
    file:{regions:[{id:"selected",theory:{path:"papers/research.pdf"},summary:"SECRET_SUMMARY"},
      {id:"unrelated",theory:{path:"unrelated.pdf"}}],
      links:[{id:"wire",regionId:"selected",code:{path:"code/original/python.py"},note:"SECRET_NOTE"}]}} as unknown as TheoryLinksView;
  const result=await describeProject(paper,project,inventory,registry,[copy]);
  expect(result.registry.cards.map(c=>c.id)).toEqual(["selected"]);
  expect(result.registry.links[0].current).toBe(hash);
  expect(result.documents.map(d=>d.path)).toEqual(["theory/report.md"]);
  expect(JSON.stringify(result)).not.toMatch(/PRIVATE_ROOT|SECRET_SUMMARY|SECRET_NOTE|unrelated/);
  await expect(describeProject(paper,project,inventory,{...registry,hash:after},[])).rejects.toThrow("变化");
});
