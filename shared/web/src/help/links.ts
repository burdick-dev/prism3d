import type { Link } from "mdast";
import { type HelpLink, helpId } from "./page.ts";

export type LinkTarget =
  | { readonly kind: "help"; readonly link: HelpLink }
  | { readonly kind: "site"; readonly path: string }
  | { readonly kind: "external" }
  | { readonly kind: "repository" }
  | { readonly kind: "unknown" };

// GitHub redirects the former owner. Reject files under either name, not the repository or its issues.
const repositoryPath = "(?:prism3d-app|burdick-dev)/prism3d/";
const repositoryFile = new RegExp(
  String.raw`^https?://(?:(?:www\.)?github\.com(?::443)?/${repositoryPath}(?:blob|raw|tree)/|raw\.githubusercontent\.com(?::443)?/${repositoryPath})`,
  "i",
);
const sitePath = /^[a-z0-9-]+(?:\/[a-z0-9-]+)*(?:#[\p{L}\p{N}-]+)?$/u;

function helpTarget(address: string, line: number): LinkTarget {
  const [id = "", section = null, ...rest] = address.split("#");
  if (!helpId.test(id) || section === "" || rest.length) return { kind: "unknown" };
  return { kind: "help", link: { id, section, line } };
}

export function linkTarget(url: string, line: number): LinkTarget {
  if (url.startsWith("help:")) return helpTarget(url.slice("help:".length), line);
  if (url.startsWith("site:")) {
    const path = url.slice("site:".length);
    return sitePath.test(path) ? { kind: "site", path } : { kind: "unknown" };
  }
  if (repositoryFile.test(url)) return { kind: "repository" };
  return /^https?:\/\//i.test(url) ? { kind: "external" } : { kind: "unknown" };
}

/** Leave a help or site link without an address, so the app or the site supplies one. */
export function markLink(node: Link, target: LinkTarget) {
  if (target.kind === "external") {
    node.data = { hProperties: { dataExternal: "" } };
  } else if (target.kind === "help") {
    const { id, section } = target.link;
    node.data = { hProperties: { href: undefined, dataHelp: id, dataSection: section ?? undefined } };
  } else if (target.kind === "site") {
    node.data = { hProperties: { href: undefined, dataSite: target.path } };
  }
}
