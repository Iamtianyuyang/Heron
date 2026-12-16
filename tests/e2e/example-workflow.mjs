import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";

/**
 * Fresh-start check for the bundled FlashAttention example: opens it from the
 * StartScreen example button, verifies the offline extracted project, paper
 * annotations and paper-to-source navigation.
 */
export default async function run({ page, setViewport, sleep, shot }) {
  page.setDefaultTimeout(30000);
  const dir = process.env.HERON_E2E_SHOTS;
  const capture = (name) => shot(path.join(dir, name + ".png"));
  await setViewport(1440, 900);
  const example = page.locator(".start-example");
  await example.waitFor();
  assert.match(await example.innerText(), /FlashAttention/);
  await capture("start");
  await example.click();
  await page.locator(".reading-desk").waitFor();
  await page.locator(".library-switch").waitFor();
  await page.locator(".index-document").filter({ hasText: "flash-attention.pdf" }).waitFor();

  assert.match(await page.locator(".project-switcher-name").innerText(), /FlashAttention/);
  const root = (await page.locator(".project-switcher-path").innerText()).trim();
  assert.equal(path.resolve(root), path.resolve(process.env.HERON_DATA_DIR, "flash-attention-example"));
  const links = readFileSync(path.join(root, "theory/links.yaml"), "utf8");
  assert.match(links, /reg_io_aware/);
  assert.match(links, /lnk_23_/);

  await page.locator(".index-document").filter({ hasText: "flash-attention.pdf" }).first().click();
  await page.locator(".pdf-reader").waitFor();
  await page.locator('.pdf-page[data-page="0"] .pdf-text span').first().waitFor({ timeout: 40000 });
  const cards = await page.locator(".index-card").allInnerTexts();
  assert.equal(cards.length, 10);
  assert.ok(cards.some((card) => card.includes("IO-aware 分块注意力")));
  assert.equal(await page.locator(".index-branch.is-child .index-card").count(), 1);
  await capture("reader");

  const online = page.locator(".index-card").filter({ hasText: "Online softmax" }).first();
  await online.scrollIntoViewIfNeeded();
  await online.click();
  await page.locator(".source-path-text").filter({ hasText: "flash_attn_triton.py" }).waitFor();
  await page.waitForFunction(() => {
    const lines = [...document.querySelectorAll(".source-editor-root .view-line")];
    return lines.some((line) => /m_ij|qk = qk/.test(line.textContent ?? ""));
  });
  await page.waitForFunction(() => {
    const reader = document.querySelector(".pdf-reader");
    return reader instanceof HTMLElement && reader.scrollTop > 1600;
  }, undefined, { timeout: 15000 });
  await page.waitForFunction(() => {
    const sheet = document.querySelector('.pdf-page[data-page="4"]');
    return !!sheet && sheet.querySelectorAll(".pdf-text span").length > 0;
  }, undefined, { timeout: 15000 });
  await capture("online-softmax");

  // The example is an ordinary editable local copy; its annotations survive a reopen.
  assert.equal(readFileSync(path.join(root, "theory/links.yaml"), "utf8"), links);
  const source = readFileSync(path.join(root, "code/flash_attn/flash_attn_triton.py"), "utf8");
  assert.match(source, /for start_n in range\(0, end_n, BLOCK_N\)/);
  console.log("FlashAttention example opened from StartScreen", root);
}
