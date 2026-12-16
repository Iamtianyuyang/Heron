import { computed,nextTick,onMounted,ref,shallowRef,watch } from "vue";
import type EditionPage from "../components/EditionPage.vue";
import type { TheoryRegion } from "../lib/types";
import type { TheorySelection } from "../lib/theoryAnchors";
import { localResearch } from "../lib/researchStore";
import { libraryCard,type Paper } from "../lib/paperLibrary";
import { diffPage,pagePairs,quotePage,relocate } from "../lib/editionDiff";
import { migratedPaper,type EditionEvent } from "../lib/editionLinks";
import { errorMessage } from "../lib/errors";

type Page=InstanceType<typeof EditionPage>;
export interface EditionPair {
  old:Paper;
  current:Paper;
  save:(p:Paper)=>Promise<void>;
}
export function useEditions(props:EditionPair,setBusy:(b:boolean)=>void){
  const before=ref<Page>();
  const after=ref<Page>();
  const oldPage=ref(1);
  const newPage=ref(1);
  const oldCards=computed(()=>props.old.cards.filter(c=>!c.muted));
  const active=ref(oldCards.value[0]?.id??"");
  const card=computed(()=>oldCards.value.find(c=>c.id===active.value));
  const ready=computed(()=>before.value?.ready&&after.value?.ready);
  const location=computed(()=>{
    const old=before.value?.container, next=after.value?.container, source=card.value;
    return old&&next&&source?relocate(old,next,source):undefined;
  });
  const anchorPage=computed(()=>card.value&&before.value?.container?quotePage(before.value.container,card.value):undefined);
  const linked=computed(()=>{
    const origin=Object.entries(props.current.origins??{}).find(([,o])=>o.paper===props.old.id&&o.card===active.value);
    return origin?{id:origin[0],...origin[1]}:undefined;
  });
  const missing=computed(()=>props.current.missing?.some(g=>g.paper===props.old.id&&g.card===active.value));
  const versions=shallowRef<EditionEvent[]>([]);
  const history=computed(()=>versions.value.filter(e=>(e.paper===props.current.id&&
    (e.card===linked.value?.id||e.card===active.value&&e.other===props.old.id))||
    (e.paper===props.old.id&&e.card===active.value)).reverse());

  const pairs=computed(()=>pagePairs(before.value?.texts??[],after.value?.texts??[]));
  const changes=computed(()=>pairs.value.filter(x=>!x.same));
  const diff=computed(()=>diffPage(before.value?.texts[oldPage.value-1]??"",after.value?.texts[newPage.value-1]??""));
  const notice=ref("");
  const area=shallowRef<TheoryRegion>();
  const selected=shallowRef<TheorySelection>();
  const translated=ref(false);
  const explanation=ref("");
  const pending=ref<""|"share"|"independent"|"missing"|"separate">("");
  const saving=ref(false);
  const hasTarget=computed(()=>!!(selected.value||area.value||location.value));
  const currentTarget=computed(()=>area.value?"新框 · 第 "+area.value.theory.area?.page+" 页":
     selected.value?"新版已选文字":location.value?"唯一匹配 · 已核对整段文字":"请选择新版文字或框住对应位置");
  function clear(){
    selected.value=undefined;
    area.value=undefined;
    pending.value="";
    notice.value="";
    explanation.value=card.value?.summary??"";
    after.value?.reset();
  }
  function jump(n:number){
    const pair=changes.value[n];
    if(!pair)return;
    if(pair.old)before.value?.jump(pair.old);
    if(pair.current)after.value?.jump(pair.current);
  }
  function locate(){
    const c=card.value, el=before.value?.container;
    if(!c||!el||!ready.value)return;
    before.value?.locate(c);
    const other=props.current.cards.find(c=>c.id===linked.value?.id);
    if(other){after.value?.locate(other);return;}
    const target=location.value;
    if(target){
      after.value?.locate({...c,theory:{...c.theory,area:undefined,start:{...c.theory.start,...target.start},
        end:{...c.theory.end,...target.end}}},true);
      return;
    }
    const page=quotePage(el,c);
    const pair=pairs.value.find(row=>row.old===page);
    if(pair?.current)after.value?.jump(pair.current);
  }
  function select(s:TheorySelection){if(!saving.value){selected.value=s;area.value=undefined;pending.value="";}}
  function draw(c?:TheoryRegion){if(!saving.value){area.value=c;selected.value=undefined;pending.value="";}}
  watch(active,()=>{clear();void nextTick(locate);});
  watch(ready,ok=>{if(ok&&!selected.value&&!area.value)locate();},{flush:"post"});
  async function loadHistory(){
    try{
      versions.value=await localResearch.list<EditionEvent>("study",IDBKeyRange.bound(["edition-history"],["edition-history",[]]));
    }catch{notice.value="未读出演变记录。请稍后再打开。";}
  }
  onMounted(()=>{clear(); void loadHistory();});
  async function confirm(){
    const c=card.value, old=props.old, current=props.current, action=pending.value;
    if(!c||!action||saving.value||!ready.value)return;
    const time=new Date().toISOString();
    let next:Paper;
    let message="";
    try{
      saving.value=true;
      setBusy(true);
      if(action==="separate"&&linked.value?.shared){
        const id=linked.value.id;
        next={...current,origins:{...current.origins,[id]:{...current.origins![id],shared:false,checked:time}}};
        message="现已独立保留。今后可分别编辑两份解释。";
      }else if(action==="missing"&&!linked.value&&!missing.value){
        next={...current,missing:[...current.missing??[],{paper:old.id,card:c.id,checked:time}]};
        message="已标记为待复核。旧卡片与代码连线都已保留。";
      }else if(action==="share"||action==="independent"){
        const shared=action==="share";
        const notes=shared?c.summary:explanation.value.trim();
        if(!shared&&!notes)throw new Error("请给新版写下自己的解释。");
        const target=selected.value??location.value;
        const route=area.value?"area":selected.value?"selection":"quote";
        if(!target&&!area.value)throw new Error("请在新版原文重新选择。");
        const copy=area.value?{...area.value,label:c.label,summary:notes,review:"confirmed" as const,updatedAt:time}
          :await libraryCard(target!,c.label,notes);
        copy.color=c.color;
        const parent=Object.entries(current.origins??{}).find(([,o])=>o.paper===old.id&&o.card===c.parentId);
        if(parent&&current.cards.some(x=>x.id===parent[0]&&!x.muted))copy.parentId=parent[0];
        next=migratedPaper(old,current,c,copy,{shared,translated:translated.value,route},time);
        message=shared?"两版已共享解释，各自保留原文位置。":"已独立保存新版解释。";
      }else return;
      await props.save(next);
      clear();
      notice.value=message;
      await loadHistory();
      await nextTick();
      locate();
    }catch(e){notice.value=errorMessage(e);}
    finally{setBusy(false);saving.value=false;}
  }
  return {before,after,oldPage,newPage,oldCards,active,card,ready,anchorPage,linked,missing,history,changes,diff,
    notice,selected,translated,explanation,pending,saving,hasTarget,currentTarget,clear,jump,locate,select,draw,confirm};
}
