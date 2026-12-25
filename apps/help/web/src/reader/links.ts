import type { InstalledApp } from "@prism3d/shared/runtime";
import { docsPath, sitePath } from "../../../../../shared/web/src/help/addresses";
import { linkTarget } from "../../../../../shared/web/src/help/links";
import { helpId } from "../../../../../shared/web/src/help/page";
import { helpHref } from "./publication";

export const siteOrigin = "https://prism3d.app";

function markExit(link: HTMLAnchorElement, address: string, box: boolean) {
  const host = new URL(address).hostname;
  link.href = address;
  link.target = "_blank";
  link.rel = "noopener noreferrer";
  link.append(" ↗");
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
  if (apps.some((app) => app.help?.ids.includes(id))) link.href = helpHref(id, section);
  else markExit(link, siteOrigin + docsPath(id, section), false);
}

function resolveSite(link: HTMLAnchorElement, site: string) {
  if (linkTarget(`site:${site}`, 0).kind !== "site") throw new Error("Invalid site link");
  const parent = link.parentElement;
  markExit(link, siteOrigin + sitePath(site), parent?.localName === "p" && parent.childNodes.length === 1);
}

export function resolveLink(link: HTMLAnchorElement, apps: readonly InstalledApp[]) {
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
