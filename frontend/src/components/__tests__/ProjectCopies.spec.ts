import {mount,flushPromises} from "@vue/test-utils";
import {it,expect,vi} from "vitest";
import {WorkspaceKey} from "../../composables/useWorkspace";
import {BridgeKey} from "../../lib/bridge";
import type {Revision} from "../../lib/researchHistory";
import ProjectCopies from "../ProjectCopies.vue";

it("keeps source copies separate from restoring one revision in a fork",async()=>{
  const copy=vi.fn(async()=>"copy"),refresh=vi.fn();
  const row={path:"code/a.py",after:"old",status:"saved",date:new Date().toISOString()} as Revision;
  const wrapper=mount(ProjectCopies,{
    props:{row,onRun:(fn:()=>Promise<void>)=>fn()},
    global:{provide:{[WorkspaceKey as symbol]:{state:{project:{root:"r"}},refresh},
      [BridgeKey as symbol]:{researchCopy:copy}}},
  });
  await wrapper.get("input").setValue("fork");
  await wrapper.get("select").setValue("snapshot");
  await wrapper.get("form").trigger("submit");
  await flushPromises();
  expect(copy).toHaveBeenCalledWith("r","fork",false,["code/a.py","old"]);
  expect(refresh).not.toHaveBeenCalled();
  await wrapper.get("input").setValue("second");
  await wrapper.get("select").setValue("extra");
  await wrapper.get("form").trigger("submit");
  await flushPromises();
  expect(copy).toHaveBeenLastCalledWith("r","second",true,null);
  expect(refresh).toHaveBeenCalledOnce();
  wrapper.unmount();
});
