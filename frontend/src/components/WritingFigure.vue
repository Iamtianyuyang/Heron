<script setup lang="ts">
import {computed,nextTick,onMounted,ref,shallowRef,watch} from "vue";
import {imageAsset,imageLimit,imageSrc,parsePoints,verifyImage,type Figure,type FigureAsset} from "../lib/writingAssets";
import {drawChart,chartImage} from "../lib/writingChart";
import {errorMessage} from "../lib/errors";

const props=defineProps<{kind:"image"|"chart";prior?:Figure;asset?:FigureAsset}>();
const emit=defineEmits<{close:[];accept:[figure:Figure,asset:FigureAsset]}>();
const dialog=ref<HTMLDialogElement>();
const canvas=ref<HTMLCanvasElement>();
const selected=shallowRef<FigureAsset|undefined>(props.asset);
const caption=ref(props.prior?.caption??"");
const chart=ref<"line"|"bar">(props.prior?.chart==="line"?"line":"bar");
const data=ref(props.prior?.points?.map(p=>p.name+", "+p.value).join("\n")??"");
const busy=ref(false);
const error=ref("");
const chartError=ref("");
const imageMode=computed(()=>props.kind==="image");
onMounted(()=>{dialog.value?.showModal();void nextTick(preview);});
function preview(){
  if(!canvas.value)return;
  chartError.value="";
  try{drawChart(canvas.value,chart.value,caption.value,parsePoints(data.value));}
  catch(e){chartError.value=data.value.trim()?errorMessage(e):"在左侧输入标签和数值即可预览。";}
}
watch([caption,chart,data],preview,{flush:"post"});
async function load(file?:File){
  if(!file)return;
  busy.value=true;error.value="";
  try{
    if(file.size>imageLimit)throw new Error("单张图片不能超过 20 MiB。");
    const asset=await imageAsset(await file.arrayBuffer());
    await verifyImage(asset);
    selected.value=asset;
    if(!caption.value)caption.value=file.name.replace(/\.[^.]+$/,"").slice(0,96);
  }catch(e){selected.value=undefined;error.value=errorMessage(e);}
  finally{busy.value=false;}
}
async function confirm(){
  if(busy.value||!caption.value.trim())return;
  busy.value=true;
  try{
    const title=caption.value.trim();
    if(imageMode.value&&selected.value){
      emit("accept",{path:selected.value.path,caption:title},selected.value);
    }else if(!imageMode.value&&canvas.value){
      const points=parsePoints(data.value);
      drawChart(canvas.value,chart.value,title,points);
      const png=await chartImage(canvas.value);
      emit("accept",{path:png.path,caption:title,points,chart:chart.value},png);
    }
  }catch(e){error.value=errorMessage(e);}
  finally{busy.value=false;}
}
function fileEvent(e:Event){
  const input=e.target as HTMLInputElement;
  void load(input.files?.[0]);input.value="";
}
</script>

<template>
  <dialog ref="dialog" class="figure-editor" :aria-label="imageMode?'图片附件':'图表数据'"
    @cancel.stop.prevent="!busy&&emit('close')" @keydown.esc.stop>
    <form @submit.prevent="confirm">
      <header>
        <strong>{{prior?'编辑':'插入'}}{{imageMode?'图片':'图表'}}</strong>
        <button type="button" :disabled="busy" aria-label="关闭插图" @click="emit('close')">×</button>
      </header>
      <div class="figure-content">
        <div>
          <label v-if="imageMode" class="study-field">选择本机图片
            <input type="file" accept="image/jpeg,image/png,image/webp" :disabled="busy" @change="fileEvent">
          </label>
          <label class="study-field">图题<input v-model="caption" required maxlength="96" :disabled="busy" placeholder="描述图中内容"></label>
          <template v-if="!imageMode">
            <label class="study-field">图表类型
              <select v-model="chart" :disabled="busy"><option value="bar">柱状图</option><option value="line">折线图</option></select>
            </label>
            <label class="study-field">每行一组标签和数值
              <textarea v-model="data" aria-label="图表数值" rows="7" maxlength="5200" :disabled="busy"
                :placeholder="'第一轮, 0.62\n第二轮, 0.48'"/>
            </label>
          </template>
          <p v-if="error" role="alert">{{error}}</p>
        </div>
        <div class="preview">
          <template v-if="imageMode">
            <img v-if="selected" :src="imageSrc(selected)" :alt="caption">
            <p v-else>PNG、JPEG 或 WebP，单张最多 20 MiB</p>
          </template>
          <template v-else>
            <canvas ref="canvas" v-show="!chartError" role="img" :aria-label="caption||'图表预览'"/>
            <p v-if="chartError">{{chartError}}</p>
          </template>
        </div>
      </div>
      <footer>
        <span>保存文档时把{{imageMode?'原图':'图表 PNG'}}写入 theory/media/。{{imageMode?'图片可能含拍摄信息。':'正文同时保留数据表。'}}</span>
        <button type="button" :disabled="busy" @click="emit('close')">取消</button>
        <button type="submit" class="primary-button" :disabled="busy||!caption.trim()||(imageMode?!selected:!!chartError)">
          {{prior?'应用修改':'插入文档'}}
        </button>
      </footer>
    </form>
  </dialog>
</template>
<style scoped>
dialog.figure-editor { width:min(820px,92vw); max-height:90vh; padding:0; border-radius:var(--radius-sheet); border:1px solid var(--line-strong);
  color:var(--ink); background:var(--surface); box-shadow:var(--shadow-popover); overflow:auto; }
.figure-editor::backdrop { background:rgb(12 24 46 / 25%); }
header,footer { display:flex; gap:var(--space-2); align-items:center; padding:var(--space-3) var(--space-4); }
header { border-bottom:1px solid var(--line); justify-content:space-between; }
footer { border-top:1px solid var(--line); }
footer span { flex:1; font-size:var(--type-meta); color:var(--muted); }
.figure-content { display:grid; grid-template-columns:minmax(210px,34%) minmax(0,1fr); gap:var(--space-5); padding:var(--space-5); }
.figure-content .study-field { margin-bottom:var(--space-3); }
.preview { display:grid; place-items:center; background:var(--shell); min-height:200px; border-radius:var(--radius-group); color:var(--muted); }
.preview :is(img,canvas){ display:block; max-width:100%; max-height:44vh; }
.preview p { padding:var(--space-3); }
[role=alert]{ color:var(--danger); }
@media(max-width:670px){.figure-content{grid-template-columns:minmax(0,1fr);}}
</style>
