// What an agent writes, shown the way chat programs show it: Markdown (GitHub's kind: bold, code, lists, tables, task
// lists, strike-through) drawn as React elements, never as HTML put into the page. So nothing an agent writes can run a
// script or style the page, and the page's rules (no inline style, scripts only from Workroom) hold.
//
// - HTML in the text shows as the text it is, not as elements.
// - Only http(s) and mailto links are links, and they open in a new tab with no referrer. Any other address (a file
//   path, javascript:, data:) shows as its words.
// - Pictures are not fetched (the page's rules forbid other sites, and a fetch would tell that site the page is open):
//   a picture shows as a link to it, named by its alt text.
// - A single line break is kept as a break, as the text used to show before it was Markdown.
// - A wide code block or table scrolls in its own box, so the conversation never scrolls sideways on a phone.
import { memo } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkBreaks from "remark-breaks";
import remarkGfm from "remark-gfm";

type Node = { type: string; value?: string; children?: Node[] };

// HTML in the Markdown becomes plain text, so `<div>` in a sentence shows as written instead of vanishing.
function htmlAsText() {
  const walk = (n: Node) => {
    if (n.type === "html") n.type = "text";
    n.children?.forEach(walk);
  };
  return (tree: Node) => walk(tree);
}

const OPEN = /^(https?:|mailto:)/i;
export const linkable = (href: string | null | undefined) => !!href && OPEN.test(href.trim());

const parts: Components = {
  a: ({ href, children }) => linkable(href)
    ? <a href={href} target="_blank" rel="noopener noreferrer nofollow">{children}</a>
    : <span className="md-nolink">{children}</span>,
  img: ({ src, alt }) => {
    const words = alt || "picture";
    return typeof src === "string" && linkable(src)
      ? <a className="md-img" href={src} target="_blank" rel="noopener noreferrer nofollow">{`[${words}]`}</a>
      : <span className="md-img">{`[${words}]`}</span>;
  },
  table: ({ children }) => <div className="md-table"><table>{children}</table></div>,
  pre: ({ children }) => <pre className="md-pre">{children}</pre>,
  input: ({ checked }) => <input type="checkbox" checked={!!checked} disabled readOnly aria-label={checked ? "Done" : "Not done"} />,
};

// Keep every address as written: `parts.a` decides what may be a link.
const keep = (url: string) => url;

export const Markdown = memo(function Markdown({ text, className, id }: { text: string; className?: string; id?: string }) {
  return (
    <div className={`md${className ? ` ${className}` : ""}`} id={id}>
      <ReactMarkdown remarkPlugins={[remarkGfm, remarkBreaks, htmlAsText]} components={parts} urlTransform={keep}>{text}</ReactMarkdown>
    </div>
  );
});
