import type { Grant } from "../lib/mcpGrants";
import {aiCenter} from "./useAiCenter";
import {knowledgeChannel} from "./useKnowledgeChannel";
import { reactive, type InjectionKey } from "vue";
import type { AppSettings, Bridge, PermissionRequest } from "../lib/types";
import { errorMessage } from "../lib/errors";
import { parsePermission } from "./agentTranscript";

export type Delivery="project"|"fresh"|"paired";
export type Display="peek"|"quiet"|"batch";
export interface SendOptions{
  mode:Delivery;
  session?:string;
  regionId?:string;
  paper?:string;
  excluded?:string[];
  hash?:string;
}
export const ResearchAgentKey:InjectionKey<ReturnType<typeof researchAgent>>=Symbol("research-agent");

export function extractPacket(reply:string,forStudy=false) {
  if (reply.length>262144) return "";
  const blocks=[...reply.matchAll(/^```(?:json)?\s*\n([\s\S]*?)^```/gm)];
  const raw=(blocks.at(-1)?.[1]??reply).trim();
  if (raw.length>131072) return "";
  try {
    const packet=JSON.parse(raw);
    if(forStudy)return packet?.format==="heron-study-v1"?raw:"";
    return ["heron-candidates-v1","heron-batch-v1","heron-draft-v1","heron-signed-v1"].includes(packet?.format) ? raw : "";
  } catch { return ""; }
}
export function researchAgent(bridge:Bridge,root:string,valid:()=>boolean) {
  const displayKey="heron.suggestions:"+root;
  let initial:Display="peek";
  try{
    const saved=localStorage.getItem(displayKey);
    if(saved==="quiet"||saved==="batch")initial=saved;
  }catch{/* Use the default in a temporary profile. */}
  const state=reactive({
    display:initial as Display, origin:undefined as SendOptions|undefined,away:false,
    running:false,responding:false,reply:"",packet:"",error:"",notice:"",scope:"",
    grants:[] as Grant[],studyRows:[] as string[],
    permission:undefined as PermissionRequest|undefined,
    settings:undefined as AppSettings|undefined,
  });
  function display(mode:Display){
    state.display=mode;
    if(mode!=="peek")state.away=true;
    try{localStorage.setItem(displayKey,mode);}catch{/* Current session only. */}
  }
  function moveOn(){if(state.origin)state.away=true;}
  let disposed=false;
  let active=false;
  let cancelled=false;
  const current=()=>!disposed && valid();
  async function settings() {
    const saved=await bridge.getSettings();
    if (current()) state.settings=saved;
  }
  async function run(prompt:string,scope:string,studyRows:string[]=[],options?:SendOptions) {
    if (state.running || state.packet || !current() || !prompt.trim()) return;
    state.origin=options;
    state.away=state.display!=="peek";
    state.studyRows=studyRows.slice();
    const displayed=state.settings;
    state.running=true;
    state.error=state.reply=state.packet=state.notice="";
    state.scope=scope;
    cancelled=false;
    try {
      if(options?.mode==="paired"){
        if ((await bridge.getOpenProject())?.root!==root || !current() || cancelled) return;
        if(!options.session)throw new Error("请重新核对连接。");
        const text=await knowledge.dispatch({id:crypto.randomUUID(),prompt,expires:Date.now()+30*60000,
          regionId:options.regionId,paper:options.paper},options.session);
        if(!current()||cancelled)return;
        state.reply=text;
        state.packet=extractPacket(text);
        state.notice=state.packet?"已收到本次任务的回复，等待审阅。":"请手工核对本次回复。";
        return;
      }
      const actual=await bridge.getSettings();
      if (!current() || cancelled) return;
      if (!actual.agentProgram || !displayed || JSON.stringify(displayed)!==JSON.stringify(actual)) {
        state.settings=actual;
        throw new Error("请先核对已配置的 Agent 和授权范围。");
      }
      if ((await bridge.getOpenProject())?.root!==root || !current() || cancelled) return;
      active=true;
      const reply=await bridge.runProjectAgent(prompt,event=>{
        if (!active || !current() || cancelled) return;
        if (event.kind==="permission") {
          const request=parsePermission(event.value);
          if (request) state.permission=request;
          else state.error="未识别的授权请求，请停止任务。";
        }
        if (event.kind==="notice") state.notice=event.value.slice(0,512);
      },options?.mode==="fresh");
      if (!current()) return;
      if (cancelled || reply.stopReason==="Cancelled") {state.notice="任务已停止。";return;}
      state.reply=reply.text.slice(0,262144);
      state.packet=extractPacket(reply.text,!!state.studyRows.length);
      state.notice=reply.changes.length ? "运行时另有文件变动报告，请检查磁盘与项目历史。" :
        state.packet ? "收到建议，等待审阅。" : "未收到可识别的结构化建议，请核对回复。";
    } catch (error) { if(current()&&!cancelled) state.error=errorMessage(error); }
    finally { active=false;state.running=false;state.permission=undefined; }
  }
  async function respond(option:string) {
    const request=state.permission;
    if (!request?.options.some(o=>o.optionId===option) || state.responding || !current() || !active || cancelled) return;
    state.responding=true;
    try {
      await bridge.respondPermission(request.id,option);
      if(state.permission?.id===request.id) state.permission=undefined;
    } catch(error) { state.error=errorMessage(error); }
    finally {state.responding=false;}
  }
  async function stop() {
    cancelled=true;
    moveOn();
    if(state.running&&state.origin?.mode==="paired"){
      state.notice="已停止接收。已交给客户端的任务需要在客户端中停止。";
      await knowledge.stopJob().catch(e=>{state.error=errorMessage(e);});
    }
    if (active) await bridge.cancelAgent().catch(e=>{state.error=errorMessage(e);});
  }
  const ai=aiCenter(bridge,root,current);
  const knowledge=knowledgeChannel(bridge,root,current,ai);
  function dispose() { disposed=true; knowledge.dispose(); ai.dispose(); void stop(); }
  return {state,knowledge,ai,run,stop,settings,respond,dispose,display,moveOn};
}
