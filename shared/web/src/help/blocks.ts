import type { Blockquote, Image, Paragraph, Text } from "mdast";

const marker = /^\[!(NOTE|WARNING)\][ \t]*(?:\n|$)/;
const labels = { NOTE: "Note", WARNING: "Warning" } as const;

function firstText(quote: Blockquote): { paragraph: Paragraph; text: Text } | null {
  const [paragraph] = quote.children;
  if (paragraph?.type !== "paragraph") return null;
  const [text] = paragraph.children;
  return text?.type === "text" ? { paragraph, text } : null;
}

/** Turn `> [!NOTE]` or `> [!WARNING]` into a labelled aside. A plain quote is not allowed. */
export function makeCallout(quote: Blockquote): boolean {
  const first = firstText(quote);
  const match = first && marker.exec(first.text.value);
  if (!first || !match) return false;
  const kind = match[1] === "WARNING" ? "WARNING" : "NOTE";
  first.text.value = first.text.value.slice(match[0].length);
  if (!first.text.value && first.paragraph.children.length === 1) quote.children.shift();
  quote.data = { hName: "aside", hProperties: { role: "note", dataCallout: kind.toLowerCase() } };
  quote.children.unshift({
    type: "paragraph",
    data: { hProperties: { dataCalloutLabel: "" } },
    children: [{ type: "text", value: labels[kind] }],
  });
  return true;
}

/** An image with a caption, alone in its paragraph, becomes a figure. */
export function makeFigure(paragraph: Paragraph, image: Image, caption: string) {
  image.title = null;
  paragraph.data = { hName: "figure" };
  paragraph.children = [image, { type: "text", value: caption, data: { hName: "figcaption" } }];
}
