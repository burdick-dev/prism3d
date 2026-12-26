import type { InstalledApp } from "@prism3d/shared/runtime";
import { docsPath, sitePath } from "../../../../../shared/web/src/help/addresses";
import { linkTarget } from "../../../../../shared/web/src/help/links";
import { helpId } from "../../../../../shared/web/src/help/page";
import { helpHref } from "./publication";

export const siteOrigin = "https://prism3d.app";

function markExit(link: HTMLAnchorElement, address: string, box: boolean) {
  const host = new URL(address).hostname;
  link.className = "external-link";
  link.href = address;
  link.target = "_blank";
  link.rel = "noopener noreferrer";
  const arrow = document.createElement("span");
  arrow.setAttribute("aria-hidden", "true");
  arrow.textContent = "↗";
  link.append(" ", arrow);
  const note = document.createElement("small");
  note.className = "help-link-note";
  if (box) {
    link.parentElement?.classList.add("help-link-box");
    note.textContent = `Opens ${host} in your browser · Needs an internet connection`;
  } else {
    note.textContent = ` (opens ${host} · needs internet)`;
  }
  link.after(note);
}

/** Installation is a manifest fact, not inferred from which indexes have answered. */
function resolveHelp(link: HTMLAnchorElement, apps: readonly InstalledApp[], id: string) {
  const section = link.getAttribute("data-section");
  if (!helpId.test(id)) throw new Error("Invalid Help page");
  if (section !== null && !/^[\p{L}\p{N}-]+$/u.test(section)) throw new Error("Invalid section");
  if (!apps.some((app) => app.help?.ids.includes(id))) return markExit(link, siteOrigin + docsPath(id, section), false);
  link.className = "link-chip";
  link.href = helpHref(id, section);
}

function resolveSite(link: HTMLAnchorElement, site: string) {
  if (linkTarget(`site:${site}`, 0).kind !== "site") throw new Error("Invalid site link");
  const parent = link.parentElement;
  markExit(link, siteOrigin + sitePath(site), parent?.localName === "p" && parent.childNodes.length === 1);
}

function resolveLink(link: HTMLAnchorElement, apps: readonly InstalledApp[]) {
  const id = link.getAttribute("data-help");
  const site = link.getAttribute("data-site");
  if (id !== null) return resolveHelp(link, apps, id);
  if (site !== null) return resolveSite(link, site);
  const external = link.getAttribute("href");
  if (!external || !link.hasAttribute("data-external") || linkTarget(external, 0).kind !== "external") {
    throw new Error("Invalid Help link");
  }
  markExit(link, external, false);
}

/** Keep sentences intact when moving their destinations into a wrapping row. */
function groupChips(block: Element) {
  const links = new Set<ChildNode>(
    [...block.querySelectorAll("a.link-chip")].filter((link) => link.closest("p, li") === block),
  );
  if (links.size < 2) return;
  const group = document.createElement("span");
  group.className = "help-link-group";
  group.setAttribute("role", "group");
  const onlyLinks = [...block.childNodes].every(
    (node) => links.has(node) || (node.nodeType === Node.TEXT_NODE && !node.textContent?.trim()),
  );
  if (onlyLinks) {
    group.append(...links);
    block.replaceChildren(group);
    return;
  }
  for (const link of links) {
    group.append(link.cloneNode(true));
    link.replaceWith(...link.childNodes);
  }
  if (block.localName === "p") block.after(group);
  else block.append(group);
}

export function resolveLinks(fragment: DocumentFragment, apps: readonly InstalledApp[]) {
  for (const link of fragment.querySelectorAll("a")) resolveLink(link, apps);
  // Tight Markdown lists have no paragraph wrapper.
  for (const block of fragment.querySelectorAll("p, li")) groupChips(block);
}
