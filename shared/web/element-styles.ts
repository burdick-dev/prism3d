import type { Selector } from "lightningcss";
import { transform } from "lightningcss";

const groups = new Set(["style", "media", "supports", "container"]);
const crossesBoundary = new Set(["part", "slotted"]);

function scopedSelector(tag: string, selector: Selector) {
  const [host] = selector;
  if (host?.type !== "type" || host.name !== tag) return false;
  if (selector.some((node) => node.type === "pseudo-element" && crossesBoundary.has(node.kind))) return false;
  const combinators = selector.filter((node) => node.type === "combinator");
  const [edge] = combinators;
  if (!edge) return true;
  if (combinators.length !== 1) return false;
  if (edge.value === "child") return true;
  return edge.value === "descendant" && ownedClass(tag, selector.slice(selector.indexOf(edge) + 1));
}

function ownedClass(tag: string, target: Selector) {
  return target.some((node) => node.type === "class" && node.name.startsWith(`${tag}-`));
}

/** Check the emitted stylesheet, including anything Vite inlined into it. */
export function requireScopedCss(tag: string, filename: string, source: string | Uint8Array) {
  transform({
    filename,
    code: Buffer.from(source),
    visitor: {
      Rule(rule) {
        if (!groups.has(rule.type)) throw new Error(`${tag}: global CSS rule ${rule.type} in ${filename}`);
      },
      Selector(selector) {
        if (!scopedSelector(tag, selector)) throw new Error(`${tag}: unscoped CSS selector in ${filename}`);
      },
    },
  });
}
