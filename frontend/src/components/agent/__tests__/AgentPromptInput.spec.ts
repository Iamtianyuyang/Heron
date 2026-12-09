import { mount } from "@vue/test-utils";
import { describe, expect, it } from "vitest";
import AgentPromptInput from "../AgentPromptInput.vue";

function mountInput() {
  return mount(AgentPromptInput, {
    props: {
      modelValue: "",
      disabled: false,
      running: false,
      placeholder: "",
      runtimeLabel: "测试运行时",
      modelLabel: "测试模型",
      permission: "ask",
      permissionBusy: false,
      configured: true,
    },
  });
}

describe("AgentPromptInput", () => {
  it("sends on Enter, but not while an IME composition is being committed", async () => {
    const wrapper = mountInput();
    const textarea = wrapper.get("textarea");

    await textarea.trigger("keydown", { key: "Enter" });
    expect(wrapper.emitted("send")).toHaveLength(1);

    await textarea.trigger("keydown", { key: "Enter", isComposing: true });
    await textarea.trigger("keydown", { key: "Enter", shiftKey: true });

    // WebView2 delivers the composition-confirming Enter with isComposing false
    // and keyCode 229; that keystroke must not send the draft either.
    const composing = new KeyboardEvent("keydown", {
      key: "Enter",
      bubbles: true,
      cancelable: true,
    });
    Object.defineProperty(composing, "keyCode", { value: 229 });
    textarea.element.dispatchEvent(composing);

    expect(wrapper.emitted("send")).toHaveLength(1);
  });
});
