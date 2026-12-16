import { afterEach, expect, it, vi } from "vitest";
import { marginTime, newerMargins, storeMargins } from "../marginPersistence";

const db=vi.hoisted(()=>({get:vi.fn(),writePosition:vi.fn()}));
vi.mock("../researchStore",()=>({localResearch:db}));
afterEach(()=>{vi.unstubAllGlobals();vi.resetAllMocks();});
const key="C:/demo::papers/sample.pdf";
const pos={page:4,x:.83,y:.54,width:.15};
const positions=new Map([["note",pos]]);

it("recovers just this paper's geometry after WebView storage is discarded",async()=>{
  vi.stubGlobal("indexedDB",{});
  await storeMargins(key,37,positions);
  const [batch]=db.writePosition.mock.calls[0];
  expect(batch).toEqual([{key:["reading-margins",key],value:{time:37,margins:[["note",pos]]}}]);
  db.get.mockResolvedValue(batch[0].value);
  expect(await newerMargins(key,0)).toEqual({time:37,positions});
  expect(db.get).toHaveBeenCalledWith("study",["reading-margins",key]);
  expect(await newerMargins(key,37)).toBeUndefined();
  expect(await newerMargins(key,38)).toBeUndefined();
});

it("keeps an intentional reset, drops invalid records and tolerates a missing local store",async()=>{
  vi.stubGlobal("indexedDB",{});
  await storeMargins(key,40,new Map());
  db.get.mockResolvedValue(db.writePosition.mock.calls[0][0][0].value);
  expect((await newerMargins(key,37))?.positions.size).toBe(0);
  db.get.mockResolvedValue({time:48,margins:[["good",pos],["bad",{...pos,y:-1}]]});
  expect([...(await newerMargins(key,39))!.positions.keys()]).toEqual(["good"]);
  for (const t of [undefined,null,"55",-3,Number.MAX_VALUE,NaN])expect(marginTime(t)).toBe(0);
  db.get.mockRejectedValue(new Error("unavailable"));
  db.writePosition.mockRejectedValue(new Error("unavailable"));
  expect(await newerMargins(key,0)).toBeUndefined();
  await expect(storeMargins(key,40,positions)).resolves.toBeUndefined();
});
