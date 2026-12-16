<script setup lang="ts">
import {inject,onMounted,ref,watch} from "vue";
import {ResearchAgentKey} from "../composables/useResearchAgent";
import RankControls from "./RankControls.vue";
import {methods} from "../lib/knowledgeAccess";
const channel=inject(ResearchAgentKey)!.knowledge;
const {view,run}=channel;
const input=ref(""),label=ref("");
const minutes=ref(30),selected=ref<string[]>([]);
const time=(n:number)=>new Date(n).toLocaleTimeString();
watch(input,()=>view.checked=undefined,{flush:"sync"});
watch(()=>view.choices,()=>selected.value=[]);
onMounted(()=>void run(channel.history));
async function connect(){
  await channel.connect(label.value);
  input.value=label.value="";
}
</script>
<template>
  <section class="knowledge-access" aria-label="MCP 资料访问">
    <header><h3>资料访问</h3><small :class="{live:view.heartbeat}">{{view.heartbeat?view.name+" · 已连接":view.peer?"连接中":"未连接"}}</small></header>
    <p v-if="view.status" role="status">{{view.status}}</p>
    <p v-if="view.error" role="alert">{{view.error}}</p>
    <div v-if="!view.peer">
      <p>查看本次连接读取的项目文件。分享项目外资料需单独确认，配对本身不授予读取知识库或改源码的权限。</p>
      <details>
        <summary>连接 MCP 客户端</summary>
        <p>请在可信客户端运行 <code>heron_pair_desktop</code>，两分钟内粘贴结果。重新生成会断开旧连接。</p>
        <label class="study-field">资料配对凭据<textarea v-model="input" :disabled="view.busy" rows="3" maxlength="4096" spellcheck="false"></textarea></label>
        <button :disabled="view.busy||!input.trim()" @click="run(()=>channel.identify(input))">核对资料连接</button>
        <div v-if="view.checked" class="inspect">
          <p>请与客户端核对项目和完整指纹</p>
          <code>{{view.checked.peer.fingerprint}}</code>
          <p>本次连接 · {{view.checked.peer.session}}</p>
          <label class="study-field">连接名称<input v-model="label" maxlength="60" :disabled="view.busy"></label>
          <button class="primary-button" :disabled="view.busy||!label.trim()" @click="run(connect)">确认指纹并连接</button>
        </div>
      </details>
    </div>
    <template v-else>
      <div class="controls">
        <code :title="view.peer.fingerprint">{{view.peer.fingerprint.slice(0,16)}}</code>
        <button :disabled="view.busy" @click="run(channel.pause)">{{view.paused?"恢复逐次确认":"暂停资料检索"}}</button>
        <button @click="run(channel.disconnect)" :disabled="view.busy">断开资料连接</button>
      </div>
      <p v-if="view.strict">项目仅使用自身资料。可在「补充本机资料」恢复手动选取。</p>
      <template v-else-if="view.heartbeat&&!view.paused">
        <div v-if="view.request" class="inspect request">
          <strong>资料请求 · {{view.request.regionId?"项目符号词典":methods[view.request.method]}} · {{time(view.request.expires)}} 前有效</strong>
          <blockquote>{{view.request.text}}</blockquote>
          <p v-if="view.request.regionId">区域 {{view.request.regionId}} · 仅匹配已确认位置。目录授权不包含词典，每次都需要你选择。</p>
          <details v-if="view.request.method==='semantic'">
            <summary>语义处理另需授权</summary>
            <RankControls :query="view.request.text" :request="view.request.id" inline/>
            <p>排序完成后再查看候选。没有排序结果时按关键词查找。</p>
          </details>
          <div class="controls">
            <button :disabled="view.busy" @click="run(channel.review)">本机查看候选</button>
            <button :disabled="view.busy" @click="run(channel.decline)">拒绝本次</button>
          </div>
          <template v-if="view.choices">
            <p v-if="view.choices.dictionary">只发送勾选的符号、变量、维度及释义正文，最多 8 条。请检查正文是否含私人笔记，发出后无法收回。</p>
            <p v-else>只发送勾选的卡片标题和正文，最多 8 张。资料发出后无法收回。</p>
            <div v-if="view.choices.rows.length" class="scroll">
              <label v-for="entry in view.choices.rows" :key="entry.id" class="material">
                <input type="checkbox" :value="entry.id" v-model="selected" :disabled="view.busy||selected.length>=8&&!selected.includes(entry.id)">
                <span><b>{{entry.title}}</b><span>{{entry.text}}</span><small>仅本机显示 · {{entry.source}}</small></span>
              </label>
            </div>
            <p v-else>{{view.choices.dictionary?"该区域没有已确认的匹配释义。":"当前没有可分享的匹配卡片。"}}</p>
            <button class="primary-button" :disabled="view.busy||!selected.length" @click="run(()=>channel.share([...selected]))">仅分享选中的 {{selected.length}} {{view.choices.dictionary?"条释义":"张"}}</button>
          </template>
        </div>
        <section v-if="view.grant" class="inspect">
          <strong>已授权目录检索 · {{view.grant.count}} 张</strong>
          <p>{{view.grant.label}}</p>
          <p>本次连接有效，最晚至 {{new Date(view.grant.expires).toLocaleString()}}</p>
          <button @click="run(channel.revoke)">撤销目录授权</button>
        </section>
        <details v-else>
          <summary>单独授权目录检索</summary>
          <p>允许本次连接按关键词或关联关系查找当前目录库中明确共享给本项目的已确认卡片。每次返回最多 8 张的标题和正文，之后无需逐次确认。原文、独立笔记和路径保持私有。</p>
          <button :disabled="view.busy" @click="run(channel.prepare)">预览可授权的卡片</button>
          <div class="inspect" v-if="view.preview">
            <p>{{view.preview.label}}</p>
            <template v-if="view.preview.rows.length">
              <div class="scroll">
                <section v-for="r in view.preview.rows" :key="r.id" class="material"><span><b>{{r.title}}</b><span>{{r.text}}</span></span></section>
              </div>
              <label class="controls">有效分钟数<input type="number" v-model.number="minutes" min="1" max="1440"></label>
              <p>断开连接或更换知识库即失效。内容和共享范围变化时须重新核对。已收到的请求也在本次授权内。</p>
              <button :disabled="view.busy" @click="run(()=>channel.authorize(minutes))">允许自动检索这 {{view.preview.rows.length}} 张</button>
              <button @click="view.preview=undefined">取消</button>
            </template>
            <p v-else>没有符合条件的卡片。在「论文库 → 编辑与共享范围」中允许当前项目使用后再预览。</p>
          </div>
        </details>
      </template>
    </template>
    <details v-if="view.entries.length">
      <summary>近期资料访问 · {{view.entries.length}}</summary>
      <p>仅记录连接期间通过本机 MCP 读取的项目路径和分享操作。独立客户端和其他工具的文件访问不在此处统计。</p>
      <div class="scroll history">
        <section v-for="(entry,i) in view.entries" :key="i">
          <small>{{new Date(entry.time).toLocaleString()}} · {{entry.client}}</small>
          <span>{{entry.action}}</span><code v-for="path in entry.paths" :key="path">{{path}}</code>
        </section>
      </div>
    </details>
  </section>
</template>
<style scoped>
.knowledge-access {padding-block:var(--space-3);border-bottom:1px solid var(--line);margin-bottom:var(--space-4);overflow-wrap:anywhere;}
header,.controls,.material {display:flex;align-items:center;flex-wrap:wrap;gap:var(--space-2);}
header {justify-content:space-between;}
header h3 {margin:0;}
small {color:var(--muted);font-size:var(--type-meta);}
small.live {color:var(--accent-strong);}
summary {cursor:pointer;color:var(--accent-strong);padding-block:var(--space-2);}
.controls {margin-block:var(--space-2);}
.controls code {margin-right:auto;}
.controls input {max-width:100px;}
.inspect {background:var(--accent-soft);padding:var(--space-3);border-radius:var(--radius-control);margin-block:var(--space-2);}
.inspect code {user-select:text;}
.inspect blockquote {white-space:pre-wrap;max-height:100px;overflow:auto;}
.scroll {max-height:30vh;overflow:auto;padding-inline:var(--space-2);background:var(--surface);margin-block:var(--space-2);}
.material {align-items:flex-start;flex-wrap:nowrap;}
.material,.history section {border-bottom:1px solid var(--line);padding-block:var(--space-2);}
.material > span,.history section {display:grid;gap:var(--space-1);white-space:pre-wrap;min-width:0;}
.material input {flex:none;accent-color:var(--accent);width:auto;}
[role=alert] {color:var(--danger);}
</style>

