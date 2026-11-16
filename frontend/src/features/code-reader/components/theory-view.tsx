import ReactMarkdown from "react-markdown";
import rehypeKatex from "rehype-katex";
import rehypeSlug from "rehype-slug";
import remarkMath from "remark-math";

type TheoryViewProps = { markdown: string };

export function TheoryView({ markdown }: TheoryViewProps) {
  return (
    <article className="theory">
      <ReactMarkdown remarkPlugins={[remarkMath]} rehypePlugins={[rehypeSlug, rehypeKatex]}>
        {markdown}
      </ReactMarkdown>
    </article>
  );
}
