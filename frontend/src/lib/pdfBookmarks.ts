import type { PDFDocumentProxy } from "pdfjs-dist";

type BookmarkNode = {
  title: string;
  dest: string | unknown[] | null;
  items: BookmarkNode[];
};

export type PdfBookmark = {
  title: string;
  dest: NonNullable<BookmarkNode["dest"]>;
  depth: number;
};

export function flattenPdfBookmarks(nodes: BookmarkNode[]): PdfBookmark[] {
  const result: PdfBookmark[] = [];
  const pending = nodes.map((node) => ({ node, depth: 0 })).reverse();
  while (pending.length) {
    const { node, depth } = pending.pop()!;
    if (node.dest) {
      result.push({ title: node.title.trim() || "未命名书签", dest: node.dest, depth });
    }
    for (let i = node.items.length - 1; i >= 0; i -= 1) {
      pending.push({ node: node.items[i], depth: node.dest ? depth + 1 : depth });
    }
  }
  return result;
}

export async function bookmarkPageIndex(
  pdf: Pick<PDFDocumentProxy, "getDestination" | "getPageIndex" | "numPages">,
  dest: PdfBookmark["dest"],
): Promise<number | null> {
  const target: unknown = (typeof dest === "string" ? await pdf.getDestination(dest) : dest)?.[0];
  let index: number;
  if (typeof target === "number") {
    index = target;
  } else if (target && typeof target === "object" &&
    "num" in target && typeof target.num === "number" &&
    "gen" in target && typeof target.gen === "number") {
    index = await pdf.getPageIndex({ num: target.num, gen: target.gen });
  } else {
    return null;
  }
  return Number.isInteger(index) && index >= 0 && index < pdf.numPages ? index : null;
}
