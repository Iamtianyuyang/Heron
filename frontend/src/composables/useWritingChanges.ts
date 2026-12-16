import {computed,onActivated,onBeforeUnmount,onDeactivated,onMounted,shallowRef,watch,type Ref} from "vue";
import {asPatch,sourceChanges} from "../lib/sourceChanges";
import {citationPath,parseBlocks,type Block} from "../lib/writing";
import {readReferences} from "../lib/writingFormat";
import {snapshotHash} from "../lib/projectSnapshot";
import {errorMessage} from "../lib/errors";
import type {Bridge} from "../lib/types";

export async function parseProjectNote(bridge:Bridge,file:string,content:string,base?:string|null){
  const hasIndex=(s:string)=>s.startsWith("<!-- heron:refs ");
  let meta:Block[]=[];
  if(hasIndex(content)){
    const side=(await bridge.readProjectFile(citationPath(file,content))).content;
    const hash=await snapshotHash(side);
    if(!content.startsWith("<!-- heron:refs "+hash+" -->"))throw new Error("引用文件已变化，请先复核。");
    meta=readReferences(side);
  }else if((base&&hasIndex(base))||content.startsWith("<!-- heron:block ")){
    throw new Error("引用信息缺失，无法可靠恢复原来的关联。");
  }
  return parseBlocks(content,meta);
}

export function useWritingChanges(bridge:Bridge,path:Ref<string>,base:Ref<string|null>){
  const external=shallowRef<{message:string;content?:string;valid:boolean}>();
  const delta=computed(()=>{
    const content=external.value?.content;
    if(content==null||base.value===null||content===base.value)return "";
    return asPatch(sourceChanges(base.value,content)).slice(0,6000);
  });
  let serial=0,active=false,interval=0,running=false;
  async function check(){
    if(!active||!path.value||base.value==null||document.hidden||running)return;
    const file=path.value,prior=base.value,id=++serial;
    const live=()=>active&&id===serial&&path.value===file&&base.value===prior;
    let content:string|undefined;
    running=true;
    try{
      content=(await bridge.readProjectFile(file)).content;
      if(!live())return;
      if(content!==prior||prior.startsWith("<!-- heron:refs ")){
        await parseProjectNote(bridge,file,content,prior);
      }
      if(live())external.value=content===prior?undefined:{message:"文稿已被外部编辑器修改。",valid:true,content};
    }catch(error){
      if(live())external.value={message:errorMessage(error),valid:false,content};
    }finally{running=false;}
  }
  function start(){
    if(active)return;
    active=true;
    interval=window.setInterval(check,5000);
    window.addEventListener("focus",check);
    document.addEventListener("visibilitychange",check);
    void check();
  }
  function stop(){
    active=false;
    serial++;
    clearInterval(interval);
    window.removeEventListener("focus",check);
    document.removeEventListener("visibilitychange",check);
  }
  watch([base,path],()=>{serial++;external.value=undefined;void check();});
  onMounted(start);
  onActivated(start);
  onDeactivated(stop);
  onBeforeUnmount(stop);
  return {external,delta,check};
}
