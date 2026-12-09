import DOMPurify from "dompurify";
import { afterEach, expect, it, vi } from "vitest";
import { renderMarkdown } from "monaco-editor/base/browser/markdownRenderer";

type Rendered = { element: HTMLElement };
type Render = (
  markdown: { value: string },
  options?: object,
) => Rendered;
const render = renderMarkdown as unknown as Render;

afterEach(() => {
  vi.restoreAllMocks();
});

it("sanitizes Monaco markdown through the installed DOMPurify package", () => {
  expect(DOMPurify.version).toBe("3.5.1");
  const sanitize = vi.spyOn(DOMPurify, "sanitize");
  const rendered = render({
    value: "# Benign heading\n\n**Safe** `inline code` [link](https://example.com)",
  });

  expect(sanitize).toHaveBeenCalled();
  expect(rendered.element.textContent).toContain("Benign heading");
  expect(rendered.element.textContent).toContain("inline code");
  expect(rendered.element.querySelector("a")?.textContent).toBe("link");
});
