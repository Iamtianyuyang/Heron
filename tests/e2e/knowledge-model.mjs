import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync,writeFileSync,realpathSync} from "node:fs";
import {seed} from "./research-resume.mjs";
import {seedKnowledge} from "./knowledge-agent.mjs";

export default async function({page,setViewport,shot}){
  const {root,source}=seed();
  const catalog=path.join(realpathSync(process.env.HERON_DATA_DIR),"Heron-授权测试","heron-library.json");
  const code=readFileSync(source);
  const q=s=>page.locator(s);
  const b=name=>page.getByRole("button",{name,exact:true});
  const ai=q(".ai-center");
  const ranking=ai.locator(".rank-control");
  const take=name=>shot(path.join(process.env.HERON_E2E_SHOTS,"ai-"+name+".png"));
  const cap=name=>ai.locator("button.capability").filter({has:page.getByText(name,{exact:true})}).click();
  const enter=async()=>{await b("研究").click();await b("AI 能力").click();await ai.waitFor();};
  await setViewport(1920,1080);
  page.setDefaultTimeout(18000);
  try{
    const {data,card}=await seedKnowledge(page,root,catalog);
    const p=data.papers[0];
    p.cards[0].summary="反向扩散：从随机噪声逐步预测并去掉每一步的噪声，采样生成图像。";
    for(const [id,label,summary] of [["color","图论","贝叶斯网络的图着色问题"],["citation","文献","论文的参考文献著录格式"]]){
      p.cards.unshift({...card,id,label,summary});
      p.scope[id]=[root];
    }
    writeFileSync(catalog,JSON.stringify(data));
    await enter();
    assert.equal(await ai.locator("button.capability").count(),7);
    const provider=ai.getByLabel("处理方式");
    assert.equal(await provider.inputValue(),"ollama");
    await ai.getByLabel("启用语义检索").uncheck();
    await ai.getByText("此项已关闭",{exact:false}).waitFor();
    await cap("检索");await ai.getByLabel("检索项目中的原文与卡片").fill("后验");
    await ai.locator("section > button.study-item").filter({hasText:"后验"}).waitFor();
    await cap("语义检索");await ai.getByLabel("启用语义检索").check();
    await provider.selectOption("openai");
    await b("选择密钥文件…").waitFor();
    assert.ok(await b("预览排序范围").isDisabled());
    await take("external");
    await provider.selectOption("ollama");
    await b("检查本机 Ollama 模型").waitFor();
    await cap("公式识别");
    assert.equal(await provider.inputValue(),"manual");
    await ai.getByLabel("本次材料").fill("q(x_t|x_0)");
    await ai.getByLabel("待核对的草稿").fill("条件分布 q");
    await b("关闭研究").click();
    await enter();assert.equal(await ai.getByLabel("待核对的草稿").inputValue(),"条件分布 q");
    await cap("语义检索");
    await setViewport(980,720);await take("narrow");
    await setViewport(1920,1080);
    if(process.env.HERON_TEST_LOCAL_RELEVANCE==="1"){
      await b("检查本机 Ollama 模型").click();
      await ai.getByLabel("本机排序模型").selectOption({index:1});
      await ai.getByText(/使用本机文本模型排序|使用本机向量/).waitFor();
      await ai.getByLabel("检索词",{exact:true}).fill("how to remove noise and generate an image one step at a time");
      await b("预览排序范围").click();
      await ranking.locator(".rank-list").waitFor();
      assert.equal(await ranking.locator(".rank-list b").count(),3);
      assert.doesNotMatch(await ranking.innerText(),/绝不分享|论文库秘密|主动确认/);
      await ranking.getByLabel("允许按此目录自动处理").check();await take("preview");
      await b("授权并检索").click();
      await b("关闭研究").click();
      await q(".study").waitFor({state:"hidden"});
      await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
      await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:35000});
      await q(".index-card").filter({hasText:"后验分布"}).click();
      await take("reading");
      await enter();
      assert.match(await ai.getByLabel("检索词",{exact:true}).inputValue(),/how to remove noise/);
      const first=ai.locator(".ranked article strong").first();
      await first.waitFor({timeout:110000});
      assert.equal(await first.innerText(),"反向过程");
      await take("result");
      await b("撤销目录处理授权").click();
      await b("预览排序范围").waitFor();
      assert.equal(await ai.locator(".ranked").count(),0);
    }
    await cap("卡片生成");
    assert.equal(await ai.getByLabel("待核对的草稿").inputValue(),"");
    assert.equal(await ai.getByLabel("本次材料").inputValue(),"");
    await ai.getByLabel("取材位置").selectOption("reg_forward");
    await b("加入原文和说明").click();
    assert.match(await ai.getByLabel("本次材料").inputValue(),/前向/);
    await ai.getByLabel("待核对的草稿").fill("使用重参数化表示带噪样本。");
    await b("预览追加到原文卡片").click();
    await b("确认追加到项目卡片").click();
    await ai.getByText("已追加到当前项目的原文卡片。").waitFor();
    assert.ok(readFileSync(path.join(root,"theory/links.yaml"),"utf8").includes("重参数化"));
    assert.deepEqual(readFileSync(source),code);
    assert.deepEqual(JSON.parse(readFileSync(catalog,"utf8")),data);
    console.log("knowledge-model: per-feature controls, local-only default, external access blocked, retained working state, card review OK",
      process.env.HERON_TEST_LOCAL_RELEVANCE==="1"?"real local sorting during reading OK":"");
  }catch(e){
    console.log("AI status",await ai.locator("[role=alert],[role=status]").allTextContents());
    await take("failure");throw e;
  }
}

