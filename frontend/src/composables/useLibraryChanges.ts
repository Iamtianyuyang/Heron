import { inject,onBeforeUnmount,onMounted,ref,watch } from "vue";
import { BridgeKey } from "../lib/bridge";
import { WorkspaceKey } from "./useWorkspace";
import { PaperRepositoryKey } from "./sourceActions";
import { checkSharedCards } from "../lib/libraryCopies";
import { libraryLocation } from "../lib/paperAdaptation";

export function useLibraryChanges(){
  const {state}=inject(WorkspaceKey)!;
  const bridge=inject(BridgeKey,null);
  const shelf=inject(PaperRepositoryKey,null);
  const count=ref(0);
  const error=ref(false);
  let generation=0;
  let opened="";
  let timer:number|undefined;
  let disposed=false;
  const currentDigest=()=>document.querySelector<HTMLElement>(".unified-workspace .pdf-reader[data-text-ready=true]")?.dataset.digest;
  async function refresh(){
    const digest=currentDigest();
    const path=state.theoryPath,root=state.project?.root;
    const token=++generation;
    if(!path||!root||!shelf||!digest||!bridge?.loadTheoryLinks||typeof indexedDB==="undefined"||
       path!==libraryLocation(digest)||state.theoryBinary?.path!==path||disposed)return;
    const valid=()=>!disposed&&token===generation&&root===state.project?.root&&state.theoryPath===path&&currentDigest()===digest;
    const once=opened!==digest;
    opened=digest;
    try{
      const view=await bridge.loadTheoryLinks();
      if(!valid())return;
      const open=once&&!document.querySelector("dialog[open]")&&!state.busy;
      const n=await checkSharedCards(root,digest,view,valid,open);
      if(valid()){count.value=n;error.value=false;}
    }catch{if(valid())error.value=true;}
  }
  function schedule(){
    clearTimeout(timer);
    timer=window.setTimeout(refresh,180);
  }
  function compare(){ if(state.theoryPath)shelf?.(state.theoryPath,"cards"); }
  watch(()=>[state.project?.root,state.theoryPath],()=>{
    opened="";generation++;count.value=0;error.value=false;
    schedule();
  });
  const events=["heron-links-changed","heron:library-updated","pdf-text-ready","heron-paper-titles-changed","focus"];
  onMounted(()=>{for(const event of events)window.addEventListener(event,schedule);schedule();});
  onBeforeUnmount(()=>{
    disposed=true;
    clearTimeout(timer);
    for(const event of events)window.removeEventListener(event,schedule);
  });
  return {count,error,compare};
}

