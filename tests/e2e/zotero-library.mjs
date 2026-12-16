import assert from "node:assert/strict";
import path from "node:path";
import {mkdirSync,writeFileSync,realpathSync,readFileSync} from "node:fs";
import {execFile} from "node:child_process";
import {fileURLToPath} from "node:url";
import {promisify} from "node:util";
import {seed} from "./research-resume.mjs";

// The Zotero endpoint is stubbed at the generated commands in this single
// development page. Never access a real personal database or request a grant.
async function install(page){
  return page.evaluate(async()=>{
    const {commands}=await import(location.origin+"/src/lib/bindings.ts");
    const server="zoteroTest1";
    const article={kind:"journalArticle",key:"ARTICLE1",title:"Denoising Diffusion Probabilistic Models",authors:"Ho, Jain, Abbeel",version:9,tags:["DDPM","diffusion"]};
    const child={kind:"note",key:"NOTETEST",version:3,parent:"ARTICLE1",text:"先核对后验均值。"};
    const annotation={kind:"annotation",key:"HIGHLITE",version:5,parent:"PDFITEM1",text:"方差还需要推导。",quote:"forward process posteriors",page:"3"};
    const attachment={kind:"attachment",key:"PDFITEM1",parent:"ARTICLE1",version:4,title:"DDPM · Ho et al.pdf"};
    const data={reads:[],writes:[],opened:[],child,deny:false,cancel:false};
    window.__shelfZ=data;
    commands.zoteroRead=async raw=>{
      const q=JSON.parse(raw);data.reads.push(q);
      if(data.deny)throw new Error("Zotero 未允许此操作。可继续使用本机论文或导入 JSON。");
      const rows=q.action==="attachments"?[attachment]:q.action==="notes"?[child,{...child,key:"RICHNOTE",text:"这是带格式的记录",protected:true}]:
       q.action==="annotations"?[annotation]:[article];
      return JSON.stringify({rows,server,revision:16});
    };
    commands.openZoteroItem=async(group,key,pdf)=>{data.opened.push({group,key,pdf});};
    commands.selectZoteroPdf=async(group,id,file,parent)=>{
      if(group||id!==server||file!==attachment.key||parent!==article.key)throw new Error("attachment scope");
      return commands.selectOriginalPdf(null);
    };
    commands.zoteroChange=async raw=>{
      if(data.cancel)return null;
      const req=JSON.parse(raw);
      if(req.server!==server||req.key!==child.key||req.version!==child.version||
        req.before!==child.text||req.action!=="note"||req.group||req.parent!==article.key)
        throw new Error("not the approved change");
      data.writes.push(req);
      child.text=req.text;child.version++;
      return JSON.stringify({saved:child.key,server});
    };
    return true;
  });
}
export default async function run({page,shot,setViewport}){
  assert.equal(process.env.HERON_E2E_ISOLATED,"1");
  assert.ok(process.env.HERON_E2E_APP_PID);
  const {root}=seed();
  const paper=path.join(root,"papers/ddpm.pdf"),before=readFileSync(paper);
  const dir=path.join(realpathSync(process.env.HERON_DATA_DIR),"../native-sample");
  mkdirSync(dir);assert.equal(realpathSync(dir),dir);
  const testPDF=path.join(dir,"reading.pdf");writeFileSync(testPDF,before,{flag:"wx"});
  const b=name=>page.getByRole("button",{name,exact:true});
  const q=s=>page.locator(s),field=name=>page.getByLabel(name,{exact:true});
  const notice=words=>q(".shelf .notice").filter({hasText:words}).waitFor();
  const take=name=>shot(path.join(process.env.HERON_E2E_SHOTS,"zotero-"+name+".png"));
  const ready=()=>q(".shelf .pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  const notes=async(name="NOTETEST")=>{
    await b("读取子笔记").click();
    await q(".z-exchange .items button").filter({hasText:name}).click();
    await field("Heron 对应内容").selectOption("notebook");
    await b("查看两边差异").click();
    await q(".z-exchange .changes").waitFor();
  };
  const data=()=>page.evaluate(()=>window.__shelfZ);
  page.setDefaultTimeout(14500);
  try{
    await setViewport(1760,953);
    assert.ok(await install(page));
    await b("论文库").click();await b("Zotero").click();
    assert.equal((await data()).reads.length,0);
    const input=field("Zotero 题名或条目链接");
    await input.fill("zotero://select/groups/72/items/ARTICLE1");
    await b("查找文献").click();await notice("请先明确选择");
    assert.equal((await data()).reads.length,0);
    await field("选择 Zotero 文库").selectOption({label:"群组文库"});
    await field("Zotero 群组编号").fill("72");await b("查找文献").click();
    await b("在 Zotero 中打开条目 ↗").click();
    assert.deepEqual((await data()).opened,[{group:"72",key:"ARTICLE1",pdf:false}]);
    await field("选择 Zotero 文库").selectOption({label:"个人文库"});
    await page.evaluate(()=>window.__shelfZ.deny=true);
    await input.fill("DDPM");await b("查找文献").click();await notice("JSON");
    await page.evaluate(()=>window.__shelfZ.deny=false);
    await b("查找文献").click();await q(".zotero-result").first().click();
    await b("查看 PDF 附件").click();await b("引用这份 PDF").waitFor();await take("attachment");
    await b("引用这份 PDF").click();
    const picker=fileURLToPath(new URL("./research-picker.ps1",import.meta.url));
    await promisify(execFile)("pwsh.exe",["-NoProfile","-WindowStyle","Hidden","-STA","-File",picker,"-Action","paper"],{windowsHide:true,timeout:26000});
    await notice("已在本机记录");
    await notes();
    await b("预览接收到 Heron").click();await b("确认保存到 Heron").click();
    await notice("已保存到 Heron");
    await b("在 Heron 中打开 ↗").click();await ready();
    await b("笔记").click();
    const entry=field("论文笔记");
    assert.equal(await entry.inputValue(),"先核对后验均值。");
    await entry.fill("后验均值由两个系数加权得到。");
    await q(".paper-notebook [role=status]").filter({hasText:"已保存在本机"}).waitFor();
    await b("卡片 0").click();await b("Zotero").click();
    await b("读取已关联条目 · 个人文库 · ARTICLE1").click();
    await notes("RICHNOTE");
    assert.equal(await b("预览写入 Zotero").count(),0);
    await notes();
    await b("预览写入 Zotero").click();await take("review");
    await b("取消本次核对").click();
    assert.equal((await data()).writes.length,0);
    await b("预览写入 Zotero").click();
    await page.evaluate(()=>{window.__shelfZ.child.version++;window.__shelfZ.child.text="另一端刚修改";});
    await b("确认写入 Zotero").click();await notice("已变");
    assert.equal((await data()).writes.length,0);
    await notes();
    await q(".changes").getByText("两边都有变化，需手动选择").waitFor();
    await take("conflict");
    await b("预览写入 Zotero").click();
    await page.evaluate(()=>window.__shelfZ.cancel=true);
    await b("确认写入 Zotero").click();await notice("已取消");
    assert.equal((await data()).writes.length,0);
    await page.evaluate(()=>window.__shelfZ.cancel=false);
    await notes();await b("预览写入 Zotero").click();await b("确认写入 Zotero").click();
    await notice("Zotero 已确认写入");
    assert.equal((await data()).writes.length,1);
    assert.equal((await data()).child.text,"后验均值由两个系数加权得到。");
    await setViewport(1050,717);
    const scope=q(".z-exchange summary");
    await scope.click();await field("Zotero 访问方式").selectOption("sync");
    await q(".z-exchange details").getByLabel("批注评论").check();
    await b("保存此文库的授权").click();
    await notice("不会后台同步");
    assert.equal(await b("读取子笔记").isDisabled(),true);
    await field("核对内容").selectOption("annotation");
    await b("读取批注评论").click();
    await q(".z-exchange .items button").filter({hasText:"HIGHLITE"}).click();
    await field("Heron 对应内容").selectOption("notebook");
    await b("查看两边差异").click();
    await q(".z-exchange .compare").filter({hasText:"方差还需要推导"}).waitFor();
    await take("annotation");
    assert.ok(await q(".zotero-desk main").evaluate(el=>el.scrollWidth<=el.clientWidth+1));
    await scope.click();await field("Zotero 访问方式").selectOption("strict");await b("保存此文库的授权").click();
    await field("核对内容").selectOption("note");await notes("RICHNOTE");
    assert.equal(await b("预览写入 Zotero").count(),0);
    await field("核对内容").selectOption("tags");await b("读取标签").click();
    await b("查看两边差异").click();await b("预览接收到 Heron").click();await b("确认保存到 Heron").click();
    await notice("已保存到 Heron");
    assert.equal((await data()).writes.length,1);
    await field("核对内容").selectOption("annotation");await b("读取批注评论").click();
    await q(".z-exchange .items button").filter({hasText:"HIGHLITE"}).click();
    await b("回原文预览为卡片").click();await ready();
    await b("保存到论文库").waitFor();
    assert.equal(await q(".shelf aside form textarea").inputValue(),"方差还需要推导。");
    await take("card");
    await b("保存到论文库").click();
    await q(".library-row").filter({hasText:"forward process posteriors"}).waitFor();
    await b("编辑与共享范围").click();
    await q(".shelf aside form p").filter({hasText:"只留在论文库"}).waitFor();
    assert.equal((await data()).writes.length,1);
    assert.deepEqual(readFileSync(paper),before);assert.deepEqual(readFileSync(testPDF),before);
    console.log("Mocked local Zotero bridge, native attachment selection, explicit scopes, stale review, cancel, note exchange, rich text, annotations and append-only tags passed.");
  }catch(e){
    console.log(await q(".shelf .notice,.z-exchange summary,.z-exchange strong").allTextContents());
    await take("failure");throw e;
  }
}
