import assert from "node:assert/strict";
import path from "node:path";
import {openSampling,waitForSamplingLayout} from "./block-continuity.mjs";

// Check the painted page at both limits of the native horizontal scrollbar.
// Reading scrollWidth alone misses a flex item centered beyond the left edge.
export default async function run(helpers) {
  const {page,shot}=helpers;
  const verify=await openSampling(helpers);
  const sheet=page.locator('.pdf-page[data-page="3"]').first();
  const reader=page.locator(".pdf-reader").first();
  const key=name=>page.getByRole("button",{name,exact:true}).first();
  const zoom=async (steps,to)=>{
    for(let i=0;i<Math.abs(steps);i++) await key(steps>0?"放大":"缩小").click();
    await waitForSamplingLayout(page,to);
  };
  const edge=async right=>reader.evaluate((el,right)=>{
    el.scrollLeft=right ? el.scrollWidth : 0;
    const left=el.getBoundingClientRect().left;
    const b=el.querySelector('.pdf-page[data-page="3"]').getBoundingClientRect();
    return {left:b.left-left,right:left+el.clientWidth-b.right,overflow:el.scrollWidth-el.clientWidth};
  },right);
  await waitForSamplingLayout(page);
  // Zoom a point well away from the center. A small scroll delta should
  // leave the same part of the formula directly under the cursor.
  const old = await sheet.boundingBox();
  const point = {x: Math.round(old.x + .76 * old.width), y: Math.round(old.y + .28 * old.height)};
  const fraction = {x:(point.x-old.x)/old.width, y:(point.y-old.y)/old.height};
  await page.mouse.move(point.x,point.y);
  await page.keyboard.down("Control");
  try { await page.mouse.wheel(0,-80); }
  finally { await page.keyboard.up("Control"); }
  await waitForSamplingLayout(page,1.1);
  const next = await sheet.boundingBox();
  const drift=[next.x+fraction.x*next.width-point.x,next.y+fraction.y*next.height-point.y];
  console.log("ctrl-wheel drift",drift);
  assert.ok(drift.every(x=>Math.abs(x)<1.25));
  await page.keyboard.down("Control");
  try { await page.mouse.wheel(0,80); }
  finally { await page.keyboard.up("Control"); }
  await waitForSamplingLayout(page);
  for(const scale of [1.5,2]){
    await zoom(5,scale);
    const first=await edge(false),last=await edge(true);
    console.log("page edges",scale,first,last);
    assert.ok(first.overflow>100);
    assert.ok(first.left>=-1 && first.left<=10,"the left edge must be reachable");
    assert.ok(last.right>=-1 && last.right<=10,"the right edge must be reachable");
  }
  await page.locator(".pdf-zoom-value").first().click();
  await waitForSamplingLayout(page);
  await zoom(-5,.5);
  const small=await edge(false);
  assert.equal(small.overflow,0);
  assert.ok(Math.abs(small.left-small.right)<2,"a smaller page stays centered");
  await page.locator(".pdf-zoom-value").first().click();
  await waitForSamplingLayout(page);
  assert.ok(await sheet.isVisible());
  await shot(path.join(process.env.HERON_E2E_SHOTS,"zoom-restored.png"));
  verify();
}
