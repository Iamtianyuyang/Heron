import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { seed } from "./research-resume.mjs";

export default async function run({page,setViewport,sleep,shot}) {
  const { root, source } = seed();
  const previous = readFileSync(source,"utf8");
  const file = path.join(root,"theory/links.yaml");
  const links = readFileSync(file,"utf8");
  const q = selector => page.locator(selector);
  const b = name => page.getByRole("button",{ name,exact:true });
  const checkpoint = async name => {
    await sleep(540);
    await shot(path.join(process.env.HERON_E2E_SHOTS, name + ".png"));
    return page.evaluate(() => {
      const first = [...document.querySelectorAll(".source-editor-root .line-numbers")].find(el => el.getBoundingClientRect().height);
      return {
        document: document.querySelector("#unified-theory-pane .file-tab.is-active")?.innerText,
        source: document.querySelector("#unified-code-pane .file-tab.is-active")?.innerText,
        pdf: document.querySelector(".pdf-reader")?.scrollTop ?? -1,
        first: first?.textContent, y:first?.getBoundingClientRect().top,
        active: document.querySelector(".current-line ~ .line-numbers")?.textContent,
        focused: document.querySelector(".index-card[aria-current] strong")?.textContent,
      };
    });
  };
  const same = (left, right) => {
    assert.ok(Math.abs(left.pdf - right.pdf) < 2,JSON.stringify({left,right}));
    assert.ok(Math.abs(left.y - right.y) < 2,JSON.stringify({left,right}));
    for (const key of ["first","source","document","focused","active"]) assert.equal(left[key],right[key],JSON.stringify({left,right}));
  };
  await setViewport(1920,1009);
  page.setDefaultTimeout(12000);
  await q(".recent-row").first().click();
  await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
  const ready = () => q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  await ready();
  const card = title => q(".index-card").filter({hasText:title}).first();
  await card("反向采样").click();
  await q(".region-frame.is-code[data-link-id=lnk_loop]").waitFor();
  await sleep(450);
  await page.mouse.move(620,490);
  await page.mouse.wheel(0,110);
  await page.mouse.move(1450,490);
  await page.mouse.wheel(0,150);
  const start = await checkpoint("history-start");
  assert.ok(start.pdf > 0 && start.first);
  await card("前向加噪").click();
  const other = await checkpoint("history-other");
  assert.notEqual(start.pdf,other.pdf);
  await b("阅读后退").click();
  same(start,await checkpoint("history-back"));
  await b("阅读前进").click();
  same(other,await checkpoint("history-forward"));
  await q(".index-document").filter({hasText:"ddpm.md"}).click();
  await q(".doc-markdown").waitFor();
  await sleep(500);
  await b("阅读后退").click();
  await ready();
  same(other,await checkpoint("history-doc"));
  await card("反向采样").click();
  await sleep(560);
  assert.equal(await b("阅读前进").isDisabled(),true);
  const pair = await checkpoint("history-pair");
  await b("全部文件").click();
  await page.getByLabel("筛选文件名").fill("diffusion_utils_2.py");
  await q(".explorer-row").filter({hasText:"diffusion_utils_2.py"}).last().click();
  await b("对照目录").click();
  await sleep(450);
  await b("阅读后退").click();
  same(pair,await checkpoint("history-file"));
  assert.equal(readFileSync(source,"utf8"),previous);
  assert.equal(readFileSync(file,"utf8"),links);
  console.log("Both viewports, history branches, manuscript change and cross-file back passed");
}
