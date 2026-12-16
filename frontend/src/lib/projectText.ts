import { isTextPath } from "./files";
import type { Bridge } from "./types";
import { errorMessage } from "./errors";

export function editableText(path: string) {
  if (!isTextPath(path)) return false;
  if (/^experiments\//i.test(path)) return false;
  if (/^project\.yaml$/i.test(path)) return false;
  if (/^theory\/links\.ya?ml$/i.test(path)) return false;
  return !path.split("/").some((part) => {
    const lower = part.toLowerCase();
    return (
      lower === "project.yaml" ||
      lower === ".git" ||
      lower === ".heron" ||
      lower === ".heron-ref" ||
      lower === ".heron.lock" ||
      lower.startsWith(".heron-")
    );
  });
}

// The desktop writer compares the exact prior text and checks the project root
// under its transition lock. A null base means create only, never overwrite.
export async function writeProjectText(
  bridge: Bridge, root: string, path: string, base: string | null, text: string,
) {
  if (!bridge.applyAgentChange || !root || !editableText(path)) throw new Error("此文件不可写入。");
  try {
    await bridge.applyAgentChange(root, path, base, text);
  } catch (cause) {
    const message = errorMessage(cause);
    if (message.includes("文件内容已变化")) throw new Error("磁盘文件已更改，未覆盖。请先复制草稿，再重新载入。");
    if (message.includes("目标文件已存在")) throw new Error("同名文档已存在，请更换标题。");
    throw new Error(message.replaceAll("Agent 修改", "文件修改"));
  }
}
