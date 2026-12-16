import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { deflateSync } from "node:zlib";

// Two immutable commits and no index. Never use a user's checkout, credentials,
// Git commands, remotes, or environment-specific Git initialization hooks.
function repoFixture(dir) {
  const source = path.join(dir, "code-origin");
  const git = path.join(source, ".git");
  mkdirSync(dir);
  assert.equal(realpathSync(dir), dir);
  mkdirSync(path.join(git, "refs/heads"), {recursive:true});
  mkdirSync(path.join(git, "objects"));
  const save = (name, body) => writeFileSync(name, body, {flag:"wx"});
  const object = (kind, value) => {
    const content = Buffer.from(value);
    const bytes = Buffer.concat([Buffer.from(kind+" "+content.length+"\0"), content]);
    const id = createHash("sha1").update(bytes).digest("hex");
    const base = path.join(git, "objects", id.slice(0,2));
    mkdirSync(base, {recursive:true});
    save(path.join(base,id.slice(2)), deflateSync(bytes));
    return id;
  };
  const revision = (parent, n) => {
    const blob=object("blob","scale = "+n+"\n");
    const tree=object("tree", Buffer.concat([Buffer.from("100644 scale.py\0"),Buffer.from(blob,"hex")]));
    const person="Heron Test <fixture@example.invalid> 171234567"+n+" +0800";
    return object("commit","tree "+tree+"\n"+(parent?"parent "+parent+"\n":"")+
      "author "+person+"\ncommitter "+person+"\n\n"+(parent?"Normalize variance":"Define scale")+"\n");
  };
  const first = revision(null,1);
  const last = revision(first,2);
  save(path.join(git,"HEAD"),"ref: refs/heads/master\n");
  save(path.join(git,"refs/heads/master"),last+"\n");
  save(path.join(source,"scale.py"),"scale = 31\n");
  save(path.join(source,"personal.md"),"untracked\n");
  save(path.join(dir,"test-sha.txt"),first+"\n");
  return {source,git,first,last};
}

export default async function({page,shot,setViewport}) {
  assert.equal(process.env.HERON_E2E_ISOLATED,"1");
  assert.ok(process.env.HERON_E2E_APP_PID);
  const dir=path.join(realpathSync(process.env.HERON_DATA_DIR),"../native-sample");
  const {source,git,first,last}=repoFixture(dir);
  const target=path.join(dir,"sample-v1");
  const q=s=>page.locator(s);
  const button=name=>page.getByRole("button",{name,exact:true});
  const native=async action=>{
    const script=fileURLToPath(new URL("./research-picker.ps1",import.meta.url));
    const {stdout}=await promisify(execFile)("pwsh.exe",
      ["-NoProfile","-WindowStyle","Hidden","-STA","-File",script,"-Action",action],
      {windowsHide:true,timeout:27000});
    console.log(stdout.trim());
  };
  const take=name=>shot(path.join(process.env.HERON_E2E_SHOTS,"checkout-"+name+".png"));
  const text=file=>readFileSync(file,"utf8").trim();
  page.setDefaultTimeout(15000);
  try {
    await setViewport(1740,984);
    await button("导入现有文件夹").click();
    await native("gitDirect");
    await native("gitDirectSkip");
    await q(".start-screen").waitFor();
    assert.equal(existsSync(path.join(source,"project.yaml")),false);
    await button("从 Git 提交开始").click();
    await native("gitRepo");
    await q(".checkout select").waitFor();
    assert.match(await q(".checkout .git-status").innerText(),/master.*未提交.*未跟踪/s);
    await q(".checkout select").selectOption(first);
    const name=q('.checkout input[maxlength="60"]');
    await name.fill("../wrong");
    assert.ok(await button("选择位置并核对").isDisabled());
    await name.fill("sample-v1");
    await take("preview");
    await button("选择位置并核对").click();
    await native("gitParent");
    await native("gitStop");
    await button("选择位置并核对").waitFor();
    assert.equal(existsSync(target),false);
    assert.equal(existsSync(path.join(git,"refs/heads/heron-sample-v1")),false);
    await setViewport(1170,764);
    await take("compact");
    await name.press("Enter");
    await native("gitParent");
    await native("gitCreate");
    await q("#project-switcher-button").waitFor();
    assert.equal(realpathSync((await q(".project-switcher-path").innerText()).trim()),target);
    assert.equal(text(path.join(target,"scale.py")),"scale = 1");
    assert.equal(text(path.join(git,"refs/heads/heron-sample-v1")),first);
    assert.equal(text(path.join(git,"refs/heads/master")),last);
    assert.ok(existsSync(path.join(target,"project.yaml")));
    assert.equal(existsSync(path.join(target,"personal.md")),false);
    assert.equal(existsSync(path.join(source,"project.yaml")),false);
    assert.equal(text(path.join(source,"scale.py")),"scale = 31");
    assert.equal(text(path.join(source,"personal.md")),"untracked");
    await q(".reading-desk, .unified-workspace, .start-source, .source-editor-root").first().waitFor();
    await page.waitForTimeout(620);
    await take("opened");
    if (!await q(".source-editor-root .view-line").first().isVisible()) {
      await q('button[title="scale.py"]').first().click({timeout:4400});
    }
    const row = q(".source-editor-root .view-line").filter({hasText:"scale"}).first();
    await row.click();
    await page.keyboard.press("End");
    await page.keyboard.type("7");
    await page.keyboard.press("Control+s");
    await page.getByText("已保存",{exact:true}).first().waitFor();
    assert.equal(text(path.join(target,"scale.py")),"scale = 17");
    assert.equal(text(path.join(source,"scale.py")),"scale = 31");
    await take("isolated");
    await button("从论文库添加").click();
    await q(".shelf input[multiple]").setInputFiles(path.join(process.env.HERON_DDPM_PROJECT,"papers/ddpm.pdf"));
    await q(".shelf .pdf-reader[data-text-ready=true]").waitFor({timeout:32000});
    await button("添加到当前项目").click();
    await button("确认添加论文和所选卡片").click();
    await q(".shelf").waitFor({state:"hidden"});
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    await row.waitFor();
    await take("paired");
    assert.equal(existsSync(path.join(source,"papers")),false);
    assert.equal(text(path.join(target,"scale.py")),"scale = 17");
    await q("#project-switcher-button").click();
    await page.getByRole("menuitem",{name:"关闭项目"}).click();
    await button("导入现有文件夹").click();
    await native("gitDirect");
    await native("gitDirectUse");
    await q("#project-switcher-button").waitFor();
    assert.equal(realpathSync((await q(".project-switcher-path").innerText()).trim()),source);
    assert.ok(existsSync(path.join(source,"project.yaml")));
    assert.equal(text(path.join(source,"scale.py")),"scale = 31");
    console.log("A native preview and cancellation for each flow, historical linked checkout and original-directory import all passed.");
  } catch (error) {
    await take("failure");
    console.error((await q("body").innerText()).slice(0,520));
    throw error;
  }
}
