import { getDocument, GlobalWorkerOptions } from "pdfjs-dist";
import worker from "pdfjs-dist/build/pdf.worker.min.mjs?url";
import { arxivEdition, repositoryLinks, type Paper } from "./paperLibrary";

GlobalWorkerOptions.workerSrc = worker;

// pdf.js transfers the buffer to its worker. Preserve the original for storage.
export async function inspectPaper(bytes: ArrayBuffer, id: string, name: string) {
  const job = getDocument({ data: new Uint8Array(bytes.slice(0)) });
  try {
    const pdf = await job.promise;
    const { info } = await pdf.getMetadata();
    const fields = info as Record<string, unknown>;
    const pages: string[] = [];
    let heading = "";
    for (let i = 1; i <= pdf.numPages; i++) {
      const page = await pdf.getPage(i);
      const text = await page.getTextContent();
      const body = text.items.map(t => "str" in t ? t.str + (t.hasEOL ? "\n" : "") : "").join("");
      if (i === 1) {
        const candidates = text.items.flatMap(t => "str" in t && t.str.trim().length >= 8 &&
          Math.abs(t.transform[0]) > Math.abs(t.transform[1]) && !/^arxiv\s*:/i.test(t.str.trim())
          ? [{ title: t.str.trim(), size: t.height }] : []);
        heading = candidates.sort((a, b) => b.size - a.size)[0]?.title ?? "";
      }
      const urls = (await page.getAnnotations({ intent: "display" }))
        .map(a => typeof a.url === "string" ? a.url : "").filter(Boolean);
      pages.push([body, ...urls].join("\n"));
      page.cleanup();
    }
    const paper: Paper = {
      id, name, pages: pdf.numPages, page: 1,
      title: typeof fields.Title === "string" && fields.Title.trim() ? fields.Title.trim() : heading || name.replace(/\.pdf$/i, ""),
      authors: typeof fields.Author === "string" ? fields.Author : "",
      edition: arxivEdition(pages[0] ?? "") || arxivEdition(name), category: "", tags: "",
      favorite: false, added: new Date().toISOString(), candidates: repositoryLinks(pages), cards: [],
    };
    return { paper, pages };
  } finally {
    await job.destroy();
  }
}
