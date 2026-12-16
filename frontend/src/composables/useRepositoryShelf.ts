import { computed, ref, type Ref } from "vue";
import type { Bridge } from "../lib/types";
import type { WorkspaceApi } from "./useWorkspace";
import type { Paper } from "../lib/paperLibrary";
import { localResearch } from "../lib/researchStore";
import { githubName, type RepositoryPreview } from "../lib/researchNetwork";
import { loadVersions,nextPages,projectFrameworks,repoKey,sha as fullCommit,type VersionSection } from "../lib/repositoryVersions";
import { errorMessage } from "../lib/errors";
import { sourceCopies, recordSource } from "../lib/sourceScope";

type Version = NonNullable<Paper["repos"]>[number];
const keyFor = repoKey;

export function useRepositoryShelf(bridge:Bridge, workspace:WorkspaceApi, selected:Ref<Paper|undefined>, notice:Ref<string>) {
  const repository=ref("");
  const remote=ref<RepositoryPreview>();
  const chosenCommit=ref("");
  const rationale=ref("");
  const role=ref("论文基准");
  const keywords=ref("");
  const results=ref<{full_name:string;description?:string}[]>([]);
  const pending=ref<string[]>([]);
  const outcomes=ref<string[]>([]);
  const chosenRef=ref("");
  const pages=ref<Record<VersionSection,number>>({tags:0,commits:0,branches:0});
  const frameworks=computed(()=>remote.value?projectFrameworks(remote.value):[]);
  const versions=computed(()=>{
    const data=remote.value;
    return [
      ...(data?.commits??[]).map((c,i)=>({name:"",kind:"commit",sha:c.sha,
        label:(i===0?"最新 · ":"")+c.sha.slice(0,9)+" · "+(c.commit.author?.date?.slice(0,10)??"")+" "+c.commit.message.slice(0,50)})),
      ...(data?.tags??[]).map(t=>({name:t.name,kind:"tag",sha:t.commit.sha,label:"标签 · "+t.name})),
      ...(data?.branches??[]).map(t=>({name:t.name,kind:"branch",sha:t.commit.sha,label:"分支 · "+t.name}))
    ].filter(item=>fullCommit.test(item.sha));
  });
  function selectVersion(){
    chosenCommit.value=chosenRef.value===""?"":versions.value[Number(chosenRef.value)]?.sha ?? "";
    rationale.value="";
  }
  async function pageVersions(section:VersionSection){
    const data=remote.value;
    if(!data||!pages.value[section])return;
    const page=pages.value[section];
    const result=await loadVersions(bridge,data,section,page);
    if(remote.value!==data)return;
    const prior=chosenRef.value!==""?versions.value[Number(chosenRef.value)]:undefined;
    remote.value=result.data;
    pages.value[section]=result.next;
    if(prior) {
      const now=versions.value.findIndex(v=>v.kind===prior.kind&&v.name===prior.name&&v.sha===prior.sha);
      chosenRef.value=now>=0?String(now):"";
    }
    notice.value="已列出 "+versions.value.length+" 个选项。原选定提交保持不变。";
  }
  function selectLatest(){
    chosenRef.value="0";
    selectVersion();
    rationale.value="预览时默认分支最新提交，未核对论文版本";
  }
  function clearRepository(){
    remote.value=undefined;
    chosenCommit.value="";
    chosenRef.value="";
    rationale.value="";
    role.value="论文基准";
  }
  function resetRepositories(){
    clearRepository();
    repository.value="";
    pending.value=[];
    results.value=[];
    outcomes.value=[];
    keywords.value="";
  }
  async function searchRepositories(){
    const query=keywords.value.trim();
    if (!query || !bridge.lookupResearch) return;
    results.value=[];
    const data=JSON.parse(await bridge.lookupResearch("find:"+query,0));
    results.value=(data.items??[]).filter((r:{full_name:string})=>githubName(r.full_name));
    if (!results.value.length) notice.value="未找到匹配仓库。可直接填写所有者和仓库名。";
  }
  async function inspectRepo(url:string) {
    const name=githubName(url);
    if (!name || !bridge.lookupResearch) throw new Error("请使用公开 GitHub 仓库的所有者/仓库名。");
    clearRepository();
    repository.value=name;
    notice.value="正在读取公开仓库…";
    const data:RepositoryPreview=JSON.parse(await bridge.lookupResearch("github:"+name,0));
    if (data.repository.full_name.toLowerCase()!==name.toLowerCase()) throw new Error("仓库名称不符。");
    remote.value=data;
    pages.value=nextPages(data);
    const cited=selected.value?.candidates.filter(c=>githubName(c.url)?.toLowerCase()===name.toLowerCase() && c.revision?.length===40)??[];
    const evidence=new Set(cited.map(c=>c.revision)).size===1?cited[0]:undefined;
    if (evidence?.revision && fullCommit.test(evidence.revision)) {
      chosenCommit.value=evidence.revision;
      rationale.value="原文第 "+evidence.page+" 页指定的提交";
    }
    const saved=selected.value?.repos?.filter(r=>githubName(r.url)?.toLowerCase()===name.toLowerCase())??[];
    const head=data.commits?.[0]?.sha;
    notice.value=!evidence&&cited.length?"原文列出多个不同提交，请核对出处后选择。":saved.length && head && !saved.some(r=>r.revision===head)
      ?"默认分支最新提交与清单不同。已保留原有版本，未更新本地文件。":"";
  }
  async function rememberRepo(){
    const paper=selected.value, repo=remote.value?.repository;
    if (!paper || !repo || !fullCommit.test(chosenCommit.value)) throw new Error("请选定完整提交。");
    const item=chosenRef.value!==""?versions.value[Number(chosenRef.value)]:undefined;
    const record:Version={url:"https://github.com/"+repo.full_name,
      branch:item?.kind==="branch"?item.name:item?.kind==="commit" && chosenRef.value==="0"?repo.default_branch:"",
      tag:item?.kind==="tag"?item.name:undefined,revision:chosenCommit.value,role:role.value,reason:rationale.value.trim()};
    const key=keyFor(record);
    const repos=[...(paper.repos??[]).filter(r=>keyFor(r)!==key),record];
    if (!await localResearch.putIfCurrent("library",paper.id,paper,{...paper,repos},row=>({...row,page:undefined}))) {
      throw new Error("另一处已更新论文，请重新打开论文库后重试。");
    }
    paper.repos=repos;
    if (!pending.value.includes(key)) pending.value.push(key);
    notice.value="已记入复现清单，未下载或执行源码。";
  }
  const imports=sourceCopies;
  async function importRepos(){
    const root=workspace.state.project?.root;
    if (!root || !bridge.importSourceCommit) return;
    const paper=selected.value?.id;
    const batch=(selected.value?.repos??[]).filter(r=>pending.value.includes(keyFor(r)));
    outcomes.value=[];
    let changed=false;
    for(const record of batch){
      if(root!==workspace.state.project?.root) throw new Error("项目已切换，后续下载已停止。");
      const name=githubName(record.url);
      if (!name || !fullCommit.test(record.revision)) throw new Error("无效的仓库或版本。");
      const folder="code/"+name.replace("/","--")+"-"+record.revision.slice(0,12);
      if(workspace.state.tree?.entries.some(e=>e.path===folder)){
        outcomes.value.push(folder+" 已存在，未覆盖或重复下载。");
        continue;
      }
      notice.value="正在导入 "+name+" · "+record.revision.slice(0,12);
      try {
        const [path,files,skipped,initial]=await bridge.importSourceCommit(root,name,record.revision);
        changed=true;
        outcomes.value.push(path+" 已添加 "+files+" 份文本，跳过 "+skipped+" 份文件。");
        pending.value=pending.value.filter(k=>k!==keyFor(record));
        await recordSource(root,{...record,path,files,skipped,initial,paper,imported:new Date().toISOString()});
      } catch(e){outcomes.value.push(name+" · "+errorMessage(e));}
    }
    notice.value=changed?"已添加源码，详见复现清单。":"未添加源码，请查看复现清单。";
    if (changed && root===workspace.state.project?.root) await workspace.refresh({throwOnError:true});
  }
  return { repository, remote, role, rationale, chosenCommit, chosenRef, versions, keywords, results, pending, outcomes,
    pages, frameworks, pageVersions,selectLatest,
    inspectRepo, rememberRepo, clearRepository, resetRepositories, searchRepositories, selectVersion, importRepos, imports, keyFor };
}
