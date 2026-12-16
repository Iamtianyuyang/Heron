import {afterEach,expect,it,vi} from "vitest";
import {rememberRecommendation,recommendedPosition,choosePinnedDocument,durablePin,legacyPosition,loadReadingSetup,readingOptions,recoveredPosition,storeReadingModes,storeReadingPosition} from "../researchPins";
import type {Revision} from "../researchHistory";

const fake=vi.hoisted(()=>({list:vi.fn(),get:vi.fn(),writePosition:vi.fn()}));
vi.mock("../researchStore",()=>({localResearch:fake}));
const paper="papers/old.pdf",other="papers/new.pdf";
const point={path:"code/repro.py",id:"history"};
const pin={card:"c",link:"edge"};
const row={
  ...point,...pin,paper,kind:"snapshot",status:"saved",
  registry:{regions:[{id:"c",theory:{path:paper}}],links:[{id:"edge",regionId:"c",code:{path:point.path}}]},
} as Revision;
function available(){
  vi.stubGlobal("indexedDB",{});
  vi.stubGlobal("IDBKeyRange",{bound:()=>({})});
}
afterEach(()=>{vi.unstubAllGlobals();vi.clearAllMocks();});
it("chooses the latest available explicit pin, skipping deleted documents and cleared entries",()=>{
  expect(choosePinnedDocument([
    {paper,pin,time:10},{paper:"gone",pin,time:60},{paper:other,pin:null,time:30},
  ],[paper,other])).toBe(paper);
});
it("offers only the exact confirmed saved legacy record without rewriting a missing pin",async()=>{
  available();
  const root="fixture-legacy";
  fake.list.mockResolvedValue([]);
  fake.get.mockResolvedValueOnce(undefined).mockResolvedValueOnce(point).mockResolvedValueOnce(row);
  expect(await loadReadingSetup(root,[paper],paper,()=>true)).toBe(paper);
  expect(recoveredPosition(root+"::"+paper)).toEqual({...pin,...point,recovered:true});
  expect(durablePin(root+"::"+paper)).toBeUndefined();
  expect(readingOptions(root)).toBeUndefined();
  expect(fake.writePosition).not.toHaveBeenCalled();
  expect(legacyPosition({...row,status:"pending"},paper,point)).toBeUndefined();
  expect(legacyPosition({...row,link:"other"},paper,point)).toBeUndefined();
  expect(legacyPosition(row,other,point)).toBeUndefined();
  expect(legacyPosition(row,paper,{...point,path:"code/else.py"})).toBeUndefined();
});
it("stores a complete point together and keeps an intentional unpin after restart with stale legacy data",async()=>{
  available();
  const root="fixture-pin",key=root+"::"+paper;
  await storeReadingModes(root,"pinned","notice");
  await storeReadingPosition(root,paper,pin,point);
  expect(fake.writePosition).toHaveBeenLastCalledWith([
    {key:["reading-pin",root,paper],value:expect.objectContaining({pin,paper})},
    {key:["resume",key],value:point},
  ]);
  fake.get.mockResolvedValue({startup:"pinned",change:"notice"});
  fake.list.mockResolvedValue([{paper,pin,time:12}]);
  expect(await loadReadingSetup(root,[paper,other],other,()=>true)).toBe(paper);
  expect(durablePin(key)).toEqual(pin);
  await storeReadingPosition(root,paper,null);
  expect(fake.writePosition).toHaveBeenLastCalledWith(expect.arrayContaining([{key:["resume",key],value:null}]));
  fake.list.mockResolvedValue([{paper,pin:null,time:13}]);
  await loadReadingSetup(root,[paper],paper,()=>true);
  expect(durablePin(key)).toBeNull();
  expect(recoveredPosition(key)).toBeUndefined();
  expect(fake.get).toHaveBeenCalledTimes(2);
});
it("restores automatic suggestions separately for each paper and never promotes them to pins",async()=>{
  available();
  const root="fixture-automatic";
  const suggestion={...point,...pin};
  await rememberRecommendation(root,paper,suggestion);
  expect(fake.writePosition).toHaveBeenLastCalledWith([{key:["reading-suggestion",root,paper],value:{paper,suggestion}}]);
  fake.get.mockResolvedValue({startup:"pinned",change:"diff"});
  fake.list.mockResolvedValueOnce([]).mockResolvedValueOnce([{paper:other,suggestion},{paper,suggestion:{...suggestion,link:null}}]);
  expect(await loadReadingSetup(root,[paper,other],paper,()=>true)).toBe(paper);
  expect(durablePin(root+"::"+other)).toBeUndefined();
  expect(recommendedPosition(root+"::"+other)).toEqual(suggestion);
  expect(recommendedPosition(root+"::"+paper)).toBeUndefined();
  expect(recommendedPosition("unrelated::"+other)).toBeUndefined();
});
it("ignores a switched project and never acknowledges a failed transaction",async()=>{
  available();
  const root="fixture-switched";
  fake.get.mockResolvedValue({startup:"pinned",change:"notice"});
  fake.list.mockResolvedValue([{paper,pin,time:12}]);
  expect(await loadReadingSetup(root,[paper,other],other,()=>false)).toBe(other);
  expect(readingOptions(root)).toBeUndefined();
  fake.writePosition.mockRejectedValueOnce(new Error("busy"));
  await expect(storeReadingPosition(root,paper,pin)).rejects.toThrow("busy");
  expect(durablePin(root+"::"+paper)).toBeUndefined();
});
