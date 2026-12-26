import { html, nothing } from "lit";
import { newId } from "./id";
import { projectsHref, projectsIngress } from "./owner";

export const LIBRARY = "/library";
export const DISCOVER = `${LIBRARY}/discover`;
export const IMPORT_PROJECT = `${LIBRARY}/import`;
export const WORKSPACE = "/workspace";
export const UPLOADS = `${WORKSPACE}/uploads`;
export const ADD_DESIGN = "add-design";

export const inWorkspace = (path: string) => path === WORKSPACE || path.startsWith(`${WORKSPACE}/`);
export const inLibrary = (path: string) => path === LIBRARY || path.startsWith(`${LIBRARY}/`);

function logicalPath(pathname: string, page: Document) {
  const prefix = projectsIngress(page);
  if (pathname === prefix) return "/";
  return pathname.startsWith(`${prefix}/`) ? pathname.slice(prefix.length) : pathname;
}

/** Resolve saved bookmarks without replacing their history entry, query or fragment. */
export function projectPath(pathname: string, page = document) {
  const path = logicalPath(pathname, page).replace(/\/+$/, "");
  if (path === "/projects" || path === "/projects/discover") return DISCOVER;
  return path.replace(/^\/projects(?=\/(?:library|workspace)(?:\/|$))/, "");
}

export const projectAddress = (id: string) => `${LIBRARY}/${encodeURIComponent(id)}`;
export const uploadAddress = (id: string) => `${UPLOADS}/${encodeURIComponent(id)}`;
export const uploadId = (path: string) => /^\/workspace\/uploads\/([\w-]+)$/.exec(path)?.[1];

export function projectId(path: string) {
  const segment = /^\/library\/([^/]+)$/.exec(path)?.[1];
  if (!segment) return null;
  try {
    return decodeURIComponent(segment);
  } catch {
    return null;
  }
}

export function signInHref(page = document) {
  const { pathname, search, hash } = page.location;
  return projectsHref(page, `/login?next=${encodeURIComponent(logicalPath(pathname, page) + search + hash)}`);
}

export type Bookmark = { title: string; url: string };
// Only carried in memory, never in history or the address.
export type ListingResult = Bookmark & {
  listing_profile_id?: string;
  domain: string;
  engine_count?: number;
  snippet: string | null;
  thumbnail_url?: string | undefined;
  details?: string;
  images?: string[];
};
export type ImportContext = { results?: ListingResult[]; bookmark?: Bookmark };
export type ReturnPoint = { trigger: string; top: number; filter: string };
export type ProjectNavigation = { trigger: string; importContext: ImportContext | undefined };

export function navigateProjects(
  to: string,
  replace = false,
  importContext?: ImportContext,
  trigger = to,
  page = document,
) {
  const view = page.defaultView;
  if (!view) return;
  const href = projectsHref(page, to);
  if (href === page.location.pathname + page.location.search + page.location.hash) return;
  const state = { projectEntry: newId() };
  if (replace) view.history.replaceState(state, "", href);
  else view.history.pushState(state, "", href);
  page.dispatchEvent(new CustomEvent<ProjectNavigation>("projects-navigate", { detail: { importContext, trigger } }));
}

type LinkOptions = {
  className?: string;
  current?: "page" | boolean;
  importContext?: ImportContext | undefined;
  returnKey?: string;
  page?: Document;
};

/** Keep a real href for opening a new tab, copying or using navigation without the layout. */
export function projectLink(
  href: string,
  content: unknown,
  { className, current, importContext, returnKey = href, page = document }: LinkOptions = {},
) {
  return html`<a class=${className ?? "link-chip"} aria-current=${current ? "page" : nothing}
    href=${projectsHref(page, href)} data-project-link=${returnKey}
    @click=${(event: MouseEvent) => follow(event, href, returnKey, importContext)}>${content}</a>`;
}

function follow(event: MouseEvent, href: string, trigger: string, context: ImportContext | undefined) {
  const modified = [event.metaKey, event.ctrlKey, event.shiftKey, event.altKey].some(Boolean);
  if (event.defaultPrevented || event.button !== 0 || modified) return;
  const anchor = event.currentTarget;
  if (!(anchor instanceof HTMLAnchorElement) || !anchor.closest("projects-page")) return;
  event.preventDefault();
  navigateProjects(href, false, context, trigger, anchor.ownerDocument);
}

export function restoreReturnFocus(root: HTMLElement, point: ReturnPoint | undefined) {
  if (!point) return;
  const links = root.querySelectorAll<HTMLAnchorElement>("a[data-project-link]");
  const link = Array.from(links).find((anchor) => anchor.dataset["projectLink"] === point.trigger);
  if (!link) {
    (root.closest("projects-page") ?? root).querySelector<HTMLElement>("[aria-current='page']")?.focus();
    return;
  }
  root.ownerDocument.defaultView?.scrollTo(0, point.top);
  link.focus({ preventScroll: true });
}
