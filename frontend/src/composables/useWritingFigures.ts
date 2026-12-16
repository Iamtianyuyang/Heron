import { computed,nextTick,ref,shallowRef,type Ref } from "vue";
import type { Bridge } from "../lib/types";
import { asMarkdown, paragraph,type Block } from "../lib/writing";
import { figurePaths,figureText,keepAssets,readAssets,type Figure,type FigureAsset,type Figures } from "../lib/writingAssets";
import { errorMessage } from "../lib/errors";

export function useWritingFigures(bridge:Bridge,blocks:Ref<Block[]>,editing:Ref<string>,report:(message:string)=>void){
  const figures=shallowRef<Figures>({});
  const dialog=ref<{kind:"image"|"chart";id?:string;prior?:Figure}>();
  const previousImage=computed(()=>dialog.value?.prior&&figures.value[dialog.value.prior.path]);
  function open(kind:"image"|"chart",b?:Block){
    const prior=b?.figure;
    if(prior&&b.text!==figureText(prior)){report("正文已另行改写，请保留文本并另插一张图。");return;}
    dialog.value={kind,id:b?.id,prior};
  }
  function editable(b:Block){
    if(!b.figure||!figures.value[b.figure.path])return false;
    try{return figureText(b.figure)===b.text;}catch{return false;}
  }
  function accept(figure:Figure,asset:FigureAsset){
    const target=dialog.value?.id;
    const text=figureText(figure);
    const next=target?blocks.value.map(b=>b.id===target?{...b,text,figure}:b):[
      ...blocks.value,{...paragraph(text),figure}
    ];
    try{
      figures.value=keepAssets(asMarkdown(next),{...figures.value,[asset.path]:asset});
      blocks.value=next;
      dialog.value=undefined;
      editing.value="";
      const id=target??next.at(-1)?.id;
      void nextTick(()=>document.querySelector('[data-writing-block="'+id+'"]')?.scrollIntoView({block:"nearest"}));
    }catch(e){report(errorMessage(e));dialog.value=undefined;}
  }
  async function restore(text:string,cache?:Figures){
    const {assets,issues}=await readAssets(bridge,figurePaths(text),cache);
    figures.value=assets;
    if(issues.length)report("有 "+issues.length+" 张附件缺失或已变化。保留原引用，请先核对。");
  }
  function snapshot(text:string){return keepAssets(text,figures.value);}
  function duplicate(b:Block,index:number){
    blocks.value.splice(index,0,{...paragraph(b.text,b.ref),figure:b.figure,policy:b.policy});
    editing.value="";
  }
  return {figures,dialog,previousImage,open,accept,editable,restore,snapshot,duplicate};
}
