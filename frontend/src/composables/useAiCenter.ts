import {reactive} from "vue";
import type {Bridge} from "../lib/types";
import {preferences,type Preferences,type Provider,type Feature} from "../lib/aiPreferences";
import type {LocalModel} from "../lib/knowledgeSelection";
import {localResearch} from "../lib/researchStore";
import type {Paper} from "../lib/paperLibrary";
import {locations} from "../lib/knowledgeLibrary";
import {errorMessage} from "../lib/errors";
import {materialVersion,materials,type Choice} from "../lib/knowledgeAccess";
import {checkPool,localAction,localRanker,rankMaterials,vectorModel,type Ranker} from "../lib/knowledgeIndex";

interface Plan{
  query:string;
  root:string;
  label:string;
  location:string;
  version:string;
  provider:string;
  engine:Ranker;
  rows:Choice[];
  requestId:string;
  connection:string;
}
interface Authorization{
  location:string;
  version:string;
  provider:string;
  expires:number;
  allowance:number;
  connection:string;
}
interface Ui{
  settings:Preferences;
  active:Feature;
  secretReady:boolean;
  models?:LocalModel[];
  loading:boolean;
  notice:string;
  issue:string;
  draft:string;
  question:string;
  query:string;
  searchText:string;
  generated:string;
  preparing:boolean;
  running:boolean;
  progress:string;
  problem:string;
  plan?:Plan;
  authorization?:Authorization;
  result?:(Omit<Plan,"rows">&{rows:(Choice&{score:number})[]});
}
const stale=()=>new Error("处理范围或服务已变更，已停止后续处理。");
const quote=(r:Ranker)=>r.kind==="openai"?"OpenAI · "+vectorModel:
  r.model.name+(r.kind==="relevance"?" · 本机文本排序":" · 本机向量");

export function aiCenter(api:Bridge,root:string,current:()=>boolean){
  const view=reactive<Ui>({settings:preferences(),active:"semantic",secretReady:false,loading:false,notice:"",issue:"",
    draft:"",question:"",query:"",searchText:"",generated:"",preparing:false,running:false,progress:"",problem:""});
  const key=["ai-settings",root];
  const fields=new Map<Feature,{draft:string;question:string;generated:string}>();
  function selectFeature(k:Feature){
    if(view.loading||k===view.active)return;
    const {draft,question,generated}=view;
    fields.set(view.active,{draft,question,generated});
    const next=fields.get(k);
    view.active=k;
    view.draft=next?.draft??"";
    view.question=next?.question??"";
    view.generated=next?.generated??"";
    view.issue=view.notice="";
  }
  let saved:Preferences|undefined;
  let ready:Promise<void>|undefined;
  let credential="";
  let revision=0;
  let disposed=false;
  let requestVersion=0;
  const valid=()=>!disposed&&current();
  async function ensure(){
    if(!ready){
      ready=(async()=>{
        const data=await localResearch.get<Preferences>("study",key);
        if(!valid())throw stale();
        saved=data;
        view.settings=preferences(data);
      })();
      ready.catch(()=>ready=undefined);
    }
    return ready;
  }
  function cancel(){
    revision++;
    requestVersion++;
    view.plan=view.result=undefined;
    view.running=view.preparing=false;
    view.problem=view.progress="";
  }
  function revoke(){
    cancel();
    view.authorization=undefined;
  }
  function forget(){
    revoke();
    const old=credential;
    credential="";
    view.secretReady=false;
    if(old)void api.forgetEmbeddingKey?.(old).catch(()=>{});
  }
  async function credentialDialog(){
    if(!api.selectEmbeddingKey||!valid())throw new Error("请使用桌面应用。");
    forget();
    const candidate=crypto.randomUUID();
    if(await api.selectEmbeddingKey(root,candidate)){
      if(!valid()){await api.forgetEmbeddingKey?.(candidate);return;}
      credential=candidate;
      view.secretReady=true;
      view.notice="已选择本次项目的密钥。处理内容仍需单独确认。";
    }
  }
  async function update(change:(target:Preferences)=>void){
    await ensure();
    const next=preferences(view.settings);
    change(next);
    if(!valid()||!await localResearch.putIfCurrent("study",key,saved,next))throw new Error("设置有变化，请重新打开项目核对。");
    const previous=view.settings;
    if(!next.features.semantic.enabled||next.features.semantic.provider!=="openai"){
      if(credential)forget();
    }
    if(JSON.stringify(next.features.semantic)!==JSON.stringify(previous.features.semantic)||
      next.cache!==previous.cache||JSON.stringify(next.ranking)!==JSON.stringify(previous.ranking))revoke();
    saved=next;
    view.settings=next;
    view.notice="已为当前项目保存。";
  }
  const enabled=(k:Feature,on:boolean)=>update(data=>data.features[k].enabled=on);
  const provider=(k:Feature,v:Provider)=>update(data=>data.features[k].provider=v);
  const cache=(v:boolean)=>update(data=>data.cache=v);

  async function discover(){
    if(!api.lookupResearch)throw new Error("请在桌面应用中检查模型。");
    view.models=undefined;
    const list=JSON.parse(await api.lookupResearch("local-models",0))??[];
    if(!Array.isArray(list))throw stale();
    view.models=list;
    view.notice=list.length?"已读取本机模型清单。选择模型时仅查询能力。":"本机没有可用模型，可继续用关键词。";
  }
  async function setModel(usage:"ranking"|"text",name:string){
    const model=view.models?.find(m=>m.name===name);
    if(!model)return;
    const selection={name:model.name,digest:model.digest};
    const info=await localAction<{completion:boolean;embedding:boolean}>(api,"inspect",selection,[]);
    if(!info.completion&&!(usage==="ranking"&&info.embedding))throw new Error("所选模型不具备所需能力。");
    await update(p=>p[usage]=selection);
    view.notice=usage==="text"?"已选择本机文本模型。":info.embedding?"使用本机向量。":"使用本机文本模型排序，首次加载可能需要一分钟。";
  }
  async function corpus(){
    if(!valid()||await localResearch.get<boolean>("study",["knowledge-mode",root]))throw stale();
    const {active,recent}=locations();
    const rows=materials(await localResearch.list<Paper>("library"),root,"directory");
    const version=await materialVersion(rows);
    if(!valid()||locations().active!==active)throw stale();
    const label=recent.find(v=>v.id===active)?.path??"默认本机库";
    return {location:active,label,rows,version,root};
  }
  async function resolve(){
    await ensure();
    const {features,ranking}=view.settings;
    if(!features.semantic.enabled)throw new Error("此项目已关闭语义检索，仍可用关键词和关联查找。");
    if(features.semantic.provider==="openai"){
      if(!credential)throw new Error("请在 AI 能力中为当前项目选择服务凭据。");
      return {kind:"openai",session:credential} as const;
    }
    if(!ranking)throw new Error("请选择本机模型。");
    return localRanker(api,ranking);
  }

  function covers(plan:Plan){
    const a=view.authorization;
    return !!a&&!!plan.location&&a.version===plan.version&&a.location===plan.location&&
      a.provider===plan.provider&&a.expires>Date.now()&&a.allowance>0&&
      (!plan.requestId||!!plan.connection&&a.connection===plan.connection);
  }
  async function build(query:string,requestId="",connection=""){
    const data=await corpus();
    checkPool(query,data.rows);
    const engine=await resolve();
    return {...data,query,engine,provider:quote(engine),requestId,connection};
  }
  async function execute(plan:Plan,auto:boolean,stillAllowed:()=>boolean){
    if(view.running||!valid()||!stillAllowed())throw stale();
    const token=++requestVersion;
    const id=revision;
    const grant=view.authorization;
    const currentJob=()=>id===revision&&token===requestVersion;
    if(auto){
      if(!grant||!covers(plan))throw stale();
      grant.allowance--;
    }
    view.plan=view.result=undefined;
    view.running=true;
    view.problem="";
    view.progress="正在处理 · "+plan.provider;
    const checked=async()=>{
      const fresh=await corpus();
      if(!valid()||!currentJob()||!stillAllowed()||fresh.version!==plan.version||fresh.location!==plan.location||
        (auto&&(!grant||view.authorization!==grant||grant.expires<=Date.now()))||
        (plan.engine.kind==="openai"&&(!view.secretReady||credential!==plan.engine.session)))throw stale();
    };
    try{
      const rows=await rankMaterials(api,plan.engine,plan.query,plan.rows,{
        root,location:plan.location,cache:view.settings.cache,check:checked,
        progress:(n,total)=>{if(currentJob())view.progress="已处理 "+n+" / "+total;},
      });
      if(!currentJob()||!valid()||!stillAllowed())throw stale();
      view.result={...plan,rows};
      view.progress="已排序 "+rows.length+" 张卡片。";
      return rows;
    }catch(e){
      if(currentJob()){
        view.problem=errorMessage(e);
        view.progress="";
        if(auto)view.authorization=undefined;
      }
      throw e;
    } finally{
      if(currentJob()){
        view.running=false;
        if(grant&&!grant.allowance)view.authorization=undefined;
      }
    }
  }
  async function prepare(query:string,requestId="",connection=""){
    if(view.running||view.preparing)return;
    const token=++requestVersion;
    if(!requestId)view.query=query;
    view.plan=view.result=undefined;
    view.preparing=true;
    view.progress=view.problem="";
    try{
      const spec=await build(query.trim(),requestId,connection);
      if(token!==requestVersion||!valid())return;
      if(covers(spec)&&!requestId)await execute(spec,true,()=>true);
      else view.plan=spec;
    }catch(e){if(token===requestVersion)view.problem=errorMessage(e);}
    finally{if(token===requestVersion||!view.running)view.preparing=false;}
  }
  async function confirm(directory:boolean,connection="",stillAllowed:()=>boolean=()=>true){
    const plan=view.plan;
    if(!plan||!valid()||!stillAllowed()||view.running)return;
    if(directory){
      if(!plan.location||connection&&plan.connection!==connection)throw stale();
      view.authorization={version:plan.version,provider:plan.provider,location:plan.location,
        expires:Date.now()+30*60000,allowance:10,connection};
    }
    try{await execute(plan,directory,stillAllowed);}
    catch{ if(directory)view.authorization=undefined; }
  }
  async function automatic(text:string,id:string,connection:string,stillAllowed:()=>boolean){
    const a=view.authorization;
    if(!a||a.connection!==connection||!connection||!id||a.expires<=Date.now()||!a.allowance||
       view.running||view.preparing||view.plan||!stillAllowed())return;
    const spec=await build(text,id,connection);
    if(!covers(spec)||!valid()||!stillAllowed()||view.authorization!==a){
      if(view.authorization===a)view.authorization=undefined;
      return;
    }
    return execute(spec,true,stillAllowed);
  }
  async function run(action:()=>Promise<void>){
    if(view.loading)return;
    view.loading=true;
    view.issue=view.notice="";
    try{await action();}
    catch(e){view.issue=errorMessage(e);}
    finally{view.loading=false;}
  }
  async function write(prompt:string){
    const {text}=view.settings;
    if(!text)throw new Error("请选择本机文本模型。");
    const feature=view.active;
    if(view.settings.features[feature].provider!=="ollama"||!view.settings.features[feature].enabled)throw stale();
    const output=await localAction<string>(api,"write",text,[prompt]);
    if(!valid()||feature!==view.active)return;
    if(typeof output!=="string"||!output.trim())throw new Error("本机没有返回文本。");
    view.generated=output;
    view.notice="已生成草稿，请核对出处。";
  }
  function clearPolicy(){revoke();}
  window.addEventListener("heron:knowledge-policy",clearPolicy);
  window.addEventListener("heron:library-updated",clearPolicy);
  function dispose(){
    disposed=true;
    window.removeEventListener("heron:knowledge-policy",clearPolicy);
    window.removeEventListener("heron:library-updated",clearPolicy);
    forget();
  }
  return {view,ensure,run,selectFeature,enabled,provider,discover,setModel,cache,credentialDialog,forget,cancel,revoke,
    prepare,confirm,automatic,write,dispose};
}
export type AiControl=ReturnType<typeof aiCenter>;

