import type { InstalledApp, Resource } from "@prism3d/shared/runtime";
import { helpId, imageFile } from "../../../../../shared/web/src/help/page";
import type { HelpPublication } from "../../../../../shared/web/src/help/publication";
import { resolveLink } from "./links";
import { readAsset } from "./publication";

const tags = new Set([
  "p",
  "em",
  "strong",
  "br",
  "pre",
  "code",
  "ul",
  "ol",
  "li",
  "table",
  "thead",
  "tbody",
  "tr",
  "th",
  "td",
  "figure",
  "figcaption",
  "img",
  "aside",
  "a",
  "h2",
  "h3",
]);
const attributes: Readonly<Record<string, readonly string[]>> = {
  h2: ["id"],
  h3: ["id"],
  a: ["href", "title", "data-help", "data-section", "data-site", "data-external"],
  aside: ["role", "data-callout"],
  p: ["data-callout-label"],
  img: ["src", "alt"],
  ol: ["start"],
  th: ["align"],
  td: ["align"],
  code: ["class"],
};

/** Parse inertly. Only the converter vocabulary can leave the template, never server controls,
 * event handlers, styles, embedded documents or network-capable attributes. */
function checkedBody(html: string, apps: readonly InstalledApp[]) {
  const template = document.createElement("template");
  template.innerHTML = html;
  const fragment = template.content;
  for (const node of fragment.querySelectorAll("*")) {
    const tag = node.localName;
    const allowed = attributes[tag] ?? [];
    if (!tags.has(tag) || node.getAttributeNames().some((key) => !allowed.includes(key))) {
      throw new Error("Unexpected Help content");
    }
    if (tag === "code") node.removeAttribute("class");
    if (tag === "aside") node.setAttribute("role", "note");
  }
  for (const link of fragment.querySelectorAll("a")) resolveLink(link, apps);
  return fragment;
}

export interface ArticleBody {
  readonly content: DocumentFragment;
  readonly images: readonly Blob[];
}

export function articleBody(source: HelpPublication, id: string, apps: readonly InstalledApp[]): Resource<ArticleBody> {
  return {
    owner: { id: "help" },
    key: ["page", source.index, id],
    staleTime: Infinity,
    async read({ signal }) {
      if (!helpId.test(id) || !source.ids.includes(id) || !source.index.endsWith("/index.json")) {
        throw new Error("Unknown Help page");
      }
      const folder = source.index.replace(/index\.json$/, `${id}/`);
      const response = await readAsset(`${folder}index.html`, signal);
      const content = checkedBody(await response.text(), apps);
      // An ordinary <img src> would silently follow even an off-site redirect.
      const images = await Promise.all(
        [...content.querySelectorAll("img")].map(async (image) => {
          const file = image.getAttribute("src");
          if (!file || !imageFile.test(file)) throw new Error("Invalid Help image");
          image.removeAttribute("src");
          return (await readAsset(folder + file, signal)).blob();
        }),
      );
      return { content, images };
    },
  };
}
