import { flushPromises, mount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { BridgeKey } from "../../lib/bridge";
import GitWorktree from "../GitWorktree.vue";

const first = "a".repeat(40);
const other = "e".repeat(40);
function scenario() {
  const previewCheckout = vi.fn().mockResolvedValue({
    id:31, root:"D:/research", branch:"base", head:first,
    recent:[[first,"Tip"],[other,"Historical"]], changed:true, untracked:true,
  });
  const createCheckout = vi.fn().mockResolvedValue(undefined);
  const ui=mount(GitWorktree,{global:{provide:{
    [BridgeKey as symbol]:{previewCheckout,createCheckout:vi.fn()},
    [WorkspaceKey as symbol]:{state:{project:null,busy:false},createCheckout},
  }}});
  return {ui,createCheckout,previewCheckout};
}
it("passes only the native selection id, new name and a complete commit to the workspace", async()=>{
  const {ui,createCheckout}=scenario();
  await ui.get("button").trigger("click");
  await flushPromises();
  expect(ui.text()).toContain("有未跟踪文件");
  await ui.get("select").setValue(other);
  const name=ui.get('input[maxlength="60"]');
  for(const value of ["a/b","NUL",".git","..","x\ny","汉".repeat(23)]){
    await name.setValue(value.replace("\n"," "));
    await ui.get("form").trigger("submit");
    expect(createCheckout).not.toHaveBeenCalled();
  }
  await name.setValue("研究-01");
  await ui.get("form").trigger("submit");
  await flushPromises();
  expect(createCheckout).toHaveBeenCalledExactlyOnceWith(31,"研究-01",other);
  expect(ui.get("select").element.value).toBe(other);
  ui.unmount();
});
it("retains the selected source when changing is cancelled and rejects an abbreviated manual SHA", async()=>{
  const {ui,createCheckout,previewCheckout}=scenario();
  await ui.get("button").trigger("click");
  await flushPromises();
  await ui.get("select").setValue("");
  const sha=ui.get('input[maxlength="40"]');
  await sha.setValue("ABCDEF");
  await ui.get("form").trigger("submit");
  expect(createCheckout).not.toHaveBeenCalled();
  previewCheckout.mockResolvedValueOnce(null);
  await ui.get("header button").trigger("click");
  await flushPromises();
  expect(ui.text()).toContain("D:/research");
  await sha.setValue(other.toUpperCase());
  await ui.get("form").trigger("submit");
  await flushPromises();
  expect(createCheckout).toHaveBeenCalledExactlyOnceWith(31,"study-aaaaaaaa",other);
  await ui.get("form").trigger("keydown.esc");
  expect(ui.find("form").exists()).toBe(false);
  ui.unmount();
});
