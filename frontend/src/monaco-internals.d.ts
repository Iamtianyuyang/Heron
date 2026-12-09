declare module "monaco-editor/base/browser/markdownRenderer" {
  export function renderMarkdown(
    markdown: import("monaco-editor/editor/editor.api").IMarkdownString,
    options?: {
      sanitizerConfig?: object;
      markedOptions?: object;
    },
  ): { element: HTMLElement };
}
