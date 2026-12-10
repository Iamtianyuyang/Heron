import { flushPromises, mount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import AgentMessage from "../AgentMessage.vue";
import { BridgeKey } from "../../../lib/bridge";
import type { Bridge } from "../../../lib/types";
import type { AgentBlock } from "../../../composables/agentTranscript";

function textBlocks(text: string): AgentBlock[] {
  return [{ type: "text", text }];
}

function mountMessage(
  text: string,
  openExternalUrl?: (url: string) => Promise<void>,
) {
  const open = vi.fn(openExternalUrl ?? (() => Promise.resolve()));
  const wrapper = mount(AgentMessage, {
    props: { role: "agent", text, blocks: textBlocks(text) },
    global: {
      provide: {
        [BridgeKey]: { openExternalUrl: open } as unknown as Bridge,
      },
    },
  });
  return { wrapper, open };
}

function clickAnchor(element: Element): MouseEvent {
  const event = new MouseEvent("click", { bubbles: true, cancelable: true });
  element.dispatchEvent(event);
  return event;
}

it("opens an external link in the system browser and prevents webview navigation", async () => {
  const { wrapper, open } = mountMessage("[docs](https://example.com/a)");
  const event = clickAnchor(wrapper.get(".agent-markdown a").element);
  await flushPromises();
  expect(event.defaultPrevented).toBe(true);
  expect(open).toHaveBeenCalledTimes(1);
  expect(open).toHaveBeenCalledWith("https://example.com/a");
});

it("normalizes a scheme-relative link to https", async () => {
  const { wrapper, open } = mountMessage("[mirror](//example.com/b)");
  const event = clickAnchor(wrapper.get(".agent-markdown a").element);
  await flushPromises();
  expect(event.defaultPrevented).toBe(true);
  expect(open).toHaveBeenCalledTimes(1);
  expect(open).toHaveBeenCalledWith("https://example.com/b");
});

it("opens a linkified bare URL", async () => {
  const { wrapper, open } = mountMessage("See https://example.com/c for details");
  const event = clickAnchor(wrapper.get(".agent-markdown a").element);
  await flushPromises();
  expect(event.defaultPrevented).toBe(true);
  expect(open).toHaveBeenCalledTimes(1);
  expect(open).toHaveBeenCalledWith("https://example.com/c");
});

it("prevents a relative link without passing it to the bridge", async () => {
  const { wrapper, open } = mountMessage("[local](docs/x.md)");
  const event = clickAnchor(wrapper.get(".agent-markdown a").element);
  await flushPromises();
  expect(event.defaultPrevented).toBe(true);
  expect(open).not.toHaveBeenCalled();
});

it("prevents an anchor with an empty href without calling the bridge", async () => {
  // markdown-it renders [text]() as <a href="">; the click must not fall
  // through to the webview even though there is nothing to open.
  const { wrapper, open } = mountMessage("[empty]()");
  const anchor = wrapper.get(".agent-markdown a").element;
  expect(anchor.getAttribute("href")).toBe("");
  const event = clickAnchor(anchor);
  await flushPromises();
  expect(event.defaultPrevented).toBe(true);
  expect(open).not.toHaveBeenCalled();
});

it("ignores a non-external scheme even when an anchor carries one", async () => {
  const { wrapper, open } = mountMessage("plain text");
  // markdown-it refuses to render a javascript: link, so place the anchor
  // directly to exercise the delegated handler's scheme guard.
  wrapper.get(".agent-markdown").element.innerHTML =
    '<a href="javascript:alert(1)">bad</a>';
  const event = clickAnchor(wrapper.get(".agent-markdown a").element);
  await flushPromises();
  expect(event.defaultPrevented).toBe(true);
  expect(open).not.toHaveBeenCalled();
});

it("ignores an ftp anchor like the document renderer does", async () => {
  const { wrapper, open } = mountMessage("plain text");
  // Both renderers share isExternalHref; ftp: is not an openable scheme.
  wrapper.get(".agent-markdown").element.innerHTML =
    '<a href="ftp://example.com/data">data</a>';
  const event = clickAnchor(wrapper.get(".agent-markdown a").element);
  await flushPromises();
  expect(event.defaultPrevented).toBe(true);
  expect(open).not.toHaveBeenCalled();
});

it("reports a failed open and clears the notice after a successful open", async () => {
  let fail = true;
  const { wrapper } = mountMessage("[docs](https://example.com/a)", () =>
    fail ? Promise.reject(new Error("权限不足")) : Promise.resolve(),
  );
  const anchor = wrapper.get(".agent-markdown a").element;
  clickAnchor(anchor);
  await flushPromises();
  const notice = wrapper.get(".agent-notice.is-error");
  expect(notice.text()).toContain("无法打开链接：权限不足");

  fail = false;
  clickAnchor(anchor);
  await flushPromises();
  expect(wrapper.find(".agent-notice.is-error").exists()).toBe(false);
});

it("renders and handles a click without a BridgeKey provider", async () => {
  const wrapper = mount(AgentMessage, {
    props: {
      role: "agent",
      text: "[docs](https://example.com/a)",
      blocks: textBlocks("[docs](https://example.com/a)"),
    },
  });
  const anchor = wrapper.get(".agent-markdown a");
  let event!: MouseEvent;
  expect(() => {
    event = clickAnchor(anchor.element);
  }).not.toThrow();
  await flushPromises();
  expect(event.defaultPrevented).toBe(true);
  expect(wrapper.find(".agent-notice.is-error").exists()).toBe(false);
});
