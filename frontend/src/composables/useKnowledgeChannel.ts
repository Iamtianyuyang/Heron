import {reactive} from "vue";
import type {AiControl} from "./useAiCenter";
import type {Bridge} from "../lib/types";
import type {Paper} from "../lib/paperLibrary";
import {dictionaryPreview} from "../lib/dictionaryAccess";
import {localResearch} from "../lib/researchStore";
import {locations} from "../lib/knowledgeLibrary";
import {readPeer,type Peer} from "../lib/mcpGrants";
import {errorMessage} from "../lib/errors";
import {
  channelId,desktopSession,verifyOffer,jobValid,type DeskJob,type JobProgress,type Query,type Receipt,type Answer
} from "../lib/mcpChannel";
import {
  allowed,lookup,materialVersion,materials,selectedRows,type Choice,type DirectoryGrant,type Scope
} from "../lib/knowledgeAccess";

type Session=Awaited<ReturnType<typeof desktopSession>>;
interface Source {location:string;label:string;rows:Choice[];version:string;dictionary?:boolean}
interface Entry {time:number;client:string;action:string;paths:string[]}
interface View {
  checked?:Receipt;
  peer?:Peer;
  request?:Query;
  choices?:Source;
  preview?:Source;
  grant?:DirectoryGrant;
  entries:Entry[];
  strict:boolean;
  paused:boolean;
  busy:boolean;
  status:string;
  error:string;
  name:string;
  heartbeat:number;
  acceptsJobs?:boolean;
  progress?:JobProgress;
}

export function knowledgeChannel(api:Bridge,root:string,valid:()=>boolean,ai:AiControl){
  const view=reactive<View>({entries:[],strict:false,paused:false,busy:false,status:"",
    error:"",name:"",heartbeat:0});
  let live:Session|undefined;
  const audit=["mcp-access",root];
  const policy=["knowledge-mode",root];
  let timer:number|undefined;
  let generation=0,recorded=0,sent=0,lastReply="",handled="";
  let disposed=false,ticking=false,approving=false;
  let writing=Promise.resolve(),sending=Promise.resolve();
  let work:{job:DeskJob;approved:boolean;resolve:(reply:string)=>void;reject:(error:Error)=>void}|undefined;
  const current=()=>!disposed&&valid();
  const check=(s:Session)=>current()&&live===s;
  const stale=()=>new Error("连接、授权或资料已变化，请重新核对。");
  const pending=(s:Session,q:Query)=>check(s)&&view.request?.id===q.id&&!view.paused&&!view.strict&&
    q.expires>Date.now()&&q.id!==handled;
  const isStrict=async()=>await localResearch.get<boolean>("study",policy)===true;
  const record=(entries:Entry[])=>{
    if(!entries.length)return writing;
    const next=writing.then(async()=>{
      const old=await localResearch.get<Entry[]>("study",audit);
      const merged=[...entries,...old??[]].slice(0,200);
      if(!await localResearch.putIfCurrent("study",audit,old,merged))throw new Error("本机记录已变化，请重试。");
      view.entries=merged;
    });
    writing=next.catch(()=>{});
    return next;
  };
  const log=(action:string)=>record([{action,time:Date.now(),client:view.name,paths:[]}]);
  async function history(){
    view.entries=await localResearch.get<Entry[]>("study",audit)??[];
    view.strict=await isStrict();
  }
  function exchange(address:string,reply:string|null){
    if(!api.exchangeMcpChannel)throw new Error("请在桌面应用中配对。");
    return api.exchangeMcpChannel(root,address,reply);
  }
  function clear(reason:string){
    generation++;
    if(ai.view.authorization?.connection||ai.view.plan?.requestId)ai.revoke();
    view.grant=view.preview=view.choices=undefined;
    view.status=reason;
  }
  function end(reason:string){
    const s=live;
    live=undefined;
    clear(reason);
    window.clearInterval(timer);
    window.removeEventListener("heron:knowledge-policy",policyChanged);
    window.removeEventListener("heron:library-updated",libraryChanged);
    window.removeEventListener("heron-dictionary-changed",dictionaryChanged);
    view.peer=view.checked=view.request=undefined;
    view.paused=false;
    view.heartbeat=0;
    view.acceptsJobs=false;
    dropJob(new Error("连接已断开，本次任务已结束。"));
    lastReply=handled="";
    recorded=sent=0;
    return s;
  }
  async function disconnect(){
    const session=end("连接已断开，本次目录授权已撤销。");
    if(session){
      await session.reply({kind:"disconnect"}).then(v=>exchange(session.address,v)).catch(()=>{});
      await log("断开连接");
    }
  }
  function dictionaryChanged(){
    if(!view.request?.regionId)return;
    generation++;
    view.choices=undefined;
    view.status="词典已更新，请重新核对释义。";
  }
  function libraryChanged(){
    if(!live)return;
    clear("知识库或共享设置变化，已取消目录授权。");
  }
  function policyChanged(){
    if(!live)return;
    view.strict=true;
    clear("项目检索范围已调整。");
    void isStrict().then(v=>view.strict=v).catch(()=>{});
  }
  async function identify(input:string){
    view.checked=undefined;
    if(!current()||live||input.length>4096)throw stale();
    const parsed=JSON.parse(input) as Receipt;
    if(parsed?.format!=="heron-channel-v1")throw new Error("请输入 heron_pair_desktop 返回的配对凭据。");
    const peer=await readPeer(JSON.stringify(parsed.peer),root);
    const data:Receipt={peer,format:parsed.format,exchange:parsed.exchange};
    const address=await channelId(data);
    await verifyOffer(data,await exchange(address,null));
    if(current()&&!live)view.checked=data;
  }
  async function connect(name:string){
    const receipt=view.checked;
    if(!receipt||live||!name.trim()||!current())throw stale();
    const address=await channelId(receipt);
    const s=await desktopSession(receipt,await exchange(address,null));
    const greeting=await s.reply({kind:"connect"});
    await history();
    if(live||view.checked!==receipt||!current())throw stale();
    view.name=name.trim().slice(0,60);
    view.error="";
    await log("核对连接 · "+receipt.peer.fingerprint);
    if(live||view.checked!==receipt||!current())throw stale();
    await exchange(address,greeting);
    if(!current()||view.checked!==receipt)return;
    live=s;
    view.peer=receipt.peer;
    view.checked=undefined;
    view.status="等待客户端确认连接…";
    sent=Date.now();
    window.addEventListener("heron:knowledge-policy",policyChanged);
    window.addEventListener("heron:library-updated",libraryChanged);
    window.addEventListener("heron-dictionary-changed",dictionaryChanged);
    timer=window.setInterval(()=>void tick(s),1000);
  }
  async function source(scope:Scope){
    if(view.strict||await isStrict())throw new Error("当前只允许项目资料。");
    const {active,recent}=locations();
    if(scope==="directory"&&!active)throw new Error("请先在论文库里选择目录知识库。");
    const papers=await localResearch.list<Paper>("library");
    const rows=materials(papers,root,scope);
    const version=await materialVersion(rows);
    if(!current()||locations().active!==active)throw stale();
    return {location:active,label:recent.find(v=>v.id===active)?.path??"默认本机库",rows,version};
  }
  async function prepare(){
    const s=live,n=generation;
    if(!s||!check(s)||view.paused||!view.heartbeat)throw stale();
    const next=await source("directory");
    if(!check(s)||n!==generation)throw stale();
    view.preview=next;
  }
  async function authorize(minutes:number){
    const s=live,peer=view.peer,approval=view.preview;
    if(!s||!peer||!approval?.rows.length||!Number.isInteger(minutes)||minutes<1||minutes>1440)throw stale();
    const fresh=await source("directory");
    if(fresh.version!==approval.version||fresh.location!==approval.location){
      view.preview=undefined;
      throw new Error("卡片或共享范围已修改，请重新预览。");
    }
    await log("单独授权目录 · "+fresh.rows.length+" 张 · "+minutes+" 分钟");
    if(!check(s)||view.preview!==approval||view.paused||view.strict)throw stale();
    generation++;
    view.grant={location:fresh.location,label:fresh.label,version:fresh.version,count:fresh.rows.length,
      fingerprint:peer.fingerprint,session:peer.session,address:s.address,expires:Date.now()+minutes*60000};
    view.choices=view.preview=undefined;
    view.status="目录授权生效，仅限当前连接。";
  }
  async function revoke(){
    clear("目录授权已撤销，恢复逐次确认。");
    await log("撤销目录授权");
  }
  async function pause(){
    view.paused=!view.paused;
    clear(view.paused?"已暂停知识库检索并撤销目录授权。":"已恢复逐次确认。");
    await log(view.paused?"暂停资料检索":"恢复逐次确认");
  }
  async function review(){
    const s=live,q=view.request,n=generation;
    if(!s||!q||!pending(s,q))throw stale();
    if(q.regionId){
      if(await isStrict())throw stale();
      const definitions=await dictionaryPreview(api,root,q);
      if(!pending(s,q)||n!==generation)throw stale();
      view.choices=definitions;
      return;
    }
    const data=await source("manual");
    if(!pending(s,q)||n!==generation)throw stale();
    const ranking=ai.view.result;
    const chosen=q.method==="semantic"&&ranking?.requestId===q.id&&ranking.location===data.location&&
      await materialVersion(materials(await localResearch.list<Paper>("library"),root,"directory"))===ranking.version?
        ranking.rows:lookup(data.rows,q);
    if(!pending(s,q)||n!==generation)throw stale();
    view.choices={...data,rows:chosen};
  }
  // All outbound frames carry the same, explicitly approved job until the
  // matching result is received. Serialize to keep AEAD serials monotonic.
  function respond(s:Session,body:Answer,ready:()=>boolean){
    const next=sending.then(async()=>{
      if(!check(s)||!ready())throw stale();
      const job=work?.approved?work.job:undefined;
      const value=await s.reply({...body,job});
      if(!check(s)||!ready()||job!==(work?.approved?work.job:undefined)||job&&!jobValid(job))throw stale();
      sent=Date.now();
      await exchange(s.address,value);
    });
    sending=next.catch(()=>{});
    return next;
  }
  function dropJob(error?:Error){
    if(error)work?.reject(error);
    work=undefined;
    view.progress=undefined;
  }
  async function stopJob(){
    if(!work)return;
    dropJob(new Error("已停止接收，已交给客户端的内容无法收回。"));
    const s=live;
    if(!s||!check(s))return;
    await respond(s,{kind:"heartbeat"},()=>true);
    await log("停止接收任务回复");
  }
  function dispatch(job:DeskJob,session:string){
    const s=live;
    const eligible=()=>!!s&&check(s)&&view.acceptsJobs&&view.peer?.session===session&&
      !!view.heartbeat&&Date.now()-view.heartbeat<20000;
    if(!s||!eligible()||work)throw stale();
    if(!jobValid(job))throw new Error("任务内容过长或已失效，请缩小范围。");
    view.progress={id:job.id,stage:"queued",pages:0,complete:0,empty:0,page:0};
    return new Promise<string>((resolve,reject)=>{
      work={job,approved:false,resolve,reject};
      const ready=()=>!!eligible()&&work?.job===job;
      void log("确认交给当前会话 · "+job.id.slice(0,8))
        .then(()=>{
          if(!ready()||!work)throw stale();
          work.approved=true;
          return respond(s,{kind:"heartbeat"},ready);
        })
        .catch(()=>{if(work?.job===job)dropJob(stale());});
    });
  }
  async function decline(){
    const s=live,q=view.request;
    if(!s||!q||!check(s))return;
    generation++;
    handled=q.id;
    view.request=view.choices=undefined;
    await respond(s,{kind:"decline",id:q.id},()=>true);
    await log("拒绝资料请求");
    view.status="本次未分享资料。";
  }
  async function share(keys?:string[],ranked?:Choice[]){
    const s=live,q=view.request,g=view.grant,peer=view.peer;
    const n=generation,manual=keys!==undefined;
    const approval=view.choices;
    if(approving||!s||!q||!peer||!pending(s,q)||manual&&!approval||!manual&&!g)throw stale();
    if(q.regionId&&(!manual||!approval?.dictionary))throw stale();
    approving=true;
    try{
      const data=q.regionId?await dictionaryPreview(api,root,q):await source(manual?"manual":"directory");
      const permitted=()=>pending(s,q)&&n===generation&&(q.regionId?data.location===root:data.location===locations().active)&&
        (manual?!!approval&&approval===view.choices&&approval.location===data.location&&approval.version===data.version:
          !!g&&view.grant===g&&allowed(g,data.location,peer.session,peer.fingerprint,s.address,data.version));
      if(!permitted()){
        if(check(s)&&generation===n){
          if(q.regionId)view.choices=undefined;
          else clear("卡片或权限有变化，已停止分享。");
        }
        throw stale();
      }
      const rows=manual?approval!.rows:ranked??lookup(data.rows,q);
      if(!manual&&q.method==="semantic"&&(!ranked||ai.view.result?.version!==data.version||
         ai.view.result?.requestId!==q.id||ai.view.result.location!==data.location))throw stale();
      if(manual&&!keys?.length)throw stale();
      const result=selectedRows(rows,keys??rows.slice(0,8).map(r=>r.id));
      const unit=q.regionId?" 条释义":" 张卡片";
      await log((manual?"手动":"目录")+"分享预检 · "+result.length+unit);
      if(await isStrict())throw stale();
      await respond(s,{kind:"share",id:q.id,rows:result},permitted);
      if(!check(s))return;
      handled=q.id;
      view.choices=view.request=undefined;
      view.status="已向当前连接提供 "+result.length+unit+"。";
      await log("已发送 · "+result.length+unit);
    }finally{approving=false;}
  }
  let ranking="";
  async function answerSemantic(s:Session,q:Query){
    if(ranking||!view.grant||!ai.view.authorization?.connection)return;
    ranking=q.id;
    const n=generation;
    const ready=()=>pending(s,q)&&n===generation;
    try{
      const rows=await ai.automatic(q.text,q.id,s.address,ready);
      if(rows&&ready())await share(undefined,rows);
    }catch(e){
      if(ready()){
        view.error=errorMessage(e);
        clear("语义处理未完成，已停止自动检索。");
      }
    }finally{ranking="";}
  }
  const connection=()=>view.grant?.address??"";
  const canRank=(id:string)=>!!live&&!!view.request&&!view.request.regionId&&view.request.id===id&&pending(live,view.request);
  async function tick(s:Session){
    if(ticking||!check(s))return;
    ticking=true;
    try{
      const input=await exchange(s.address,null);
      if(!check(s))return;
      if(input.startsWith(".")&&Date.now()-sent<9000&&!view.heartbeat)return;
      if(input!==lastReply){
        const packet=await s.read(input);
        if(!check(s))return;
        if(!view.heartbeat)view.status="已连接。项目以外的资料默认逐次确认。";
        view.heartbeat=packet.time;
        view.acceptsJobs=packet.acceptsJobs===true;
        const job=packet.job;
        if(work&&job&&job.id===work.job.id&&work.job.expires>Date.now()){
          view.progress=job;
          if(job.stage==="returned"){
            work.resolve(JSON.stringify(job.result));
            dropJob();
            if(!approving)await respond(s,{kind:"heartbeat"},()=>true);
            if(!check(s))return;
          }
        }
        const entries=packet.audit.filter(e=>e.seq>recorded);
        if(entries.length){
          await record(entries.map(e=>({time:e.time,client:view.name,action:e.tool,paths:e.paths})));
          if(!check(s))return;
          recorded=Math.max(recorded,...entries.map(e=>e.seq));
        }
        if(packet.request&&view.request&&packet.request.id===view.request.id&&
          (packet.request.regionId!==view.request.regionId||packet.request.method!==view.request.method||
           packet.request.text!==view.request.text||packet.request.expires!==view.request.expires))throw stale();
        if(packet.request?.id!==view.request?.id){
          view.choices=undefined;
          view.request=packet.request?.id!==handled?packet.request:undefined;
        }
        lastReply=input;
      }
      if(Date.now()-view.heartbeat>20000)throw stale();
      if(work&&work.job.expires<=Date.now())dropJob(new Error("等待已到期。可以缩小范围后再次发送。"));
      if(Date.now()-sent>11000&&!approving)await respond(s,{kind:"heartbeat"},()=>!approving);
      if(!check(s))return;
      if(view.grant&&view.grant.expires<=Date.now())clear("目录授权已到期。");
      if(view.request?.expires&&view.request.expires<=Date.now())view.request=view.choices=undefined;
      const request=view.request;
      if(!request||request.regionId||!view.grant||approving||!pending(s,request))return;
      if(request.method==="semantic"){void answerSemantic(s,request);return;}
      try{await share();}
      catch(e){
        if(check(s)&&!view.paused){
          clear("已暂停自动检索，请重新核对。");
          view.error=errorMessage(e);
        }
      }
    }catch{
      if(check(s))end("连接失效，已撤销本次目录授权。请重新配对。");
    }finally{ticking=false;}
  }
  async function run(action:()=>Promise<void>){
    if(view.busy)return;
    view.error="";
    view.busy=true;
    try{await action();}catch(e){view.error=errorMessage(e);}
    finally{view.busy=false;}
  }
  function dispose(){
    disposed=true;
    if(live)void disconnect().catch(()=>{});
  }
  return {view,identify,connect,history,dispatch,stopJob,prepare,authorize,revoke,pause,review,decline,share,disconnect,run,dispose,connection,canRank};
}

