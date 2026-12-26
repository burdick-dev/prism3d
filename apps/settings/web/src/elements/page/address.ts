import type { InstalledApp } from "@prism3d/shared/runtime";
import { settingsHref } from "../../../../../../shared/web/src/settings";
import { settingsHelp } from "../../../manifest.json";

export const ownerCategories = [
  { id: "printers", label: "Printers", section: "printers-settings" },
  { id: "filament", label: "Filament", section: "filament-settings" },
  { id: "projects", label: "Library", section: "projects-settings" },
] as const;
export const categories = [
  { id: "general", label: "General" },
  ...ownerCategories,
  { id: "storage", label: "Storage" },
] as const;
export type Category = (typeof categories)[number]["id"];
export type OwnerCategory = (typeof ownerCategories)[number];

// Only whole-page entries are card bookmarks. Descriptions can point to a section instead.
function cardBookmark(hash: string, entries: Readonly<Record<string, string>> = {}) {
  return Object.entries(entries).find(([name, page]) => hash === `#${name}` && !page.includes("#"))?.[0];
}

export function categoryHref(ingressPath: string, category: Category) {
  return settingsHref(ingressPath, category === "general" ? "/settings" : `/settings?category=${category}`);
}

function contributedCard(hash: string, installed: readonly InstalledApp[]) {
  const owner = installed.find(({ help }) => cardBookmark(hash, help?.settingsHelp));
  const category = ownerCategories.find(({ id }) => id === owner?.id)?.id;
  if (!category) return;
  const card = hash.slice(1);
  const overlays = category === "printers" && card.startsWith("overlay-");
  // A one-time browser source can't be reopened. Its recovery action lives on Overlay tokens.
  const target = overlays && card === "overlay-browser-source" ? "overlay-tokens" : card;
  return { category, overlays, target };
}

export function readSettingsAddress(url: URL, installed: readonly InstalledApp[] = []) {
  const target = bookmark(url);
  if (!target && url.hash) {
    const card = contributedCard(url.hash, installed);
    if (card) return card;
  }
  const requested = target ? (target === "storage" ? target : "general") : url.searchParams.get("category");
  return {
    category: categories.find(({ id }) => id === requested)?.id ?? "general",
    overlays: !target && url.searchParams.get("view") === "overlays",
    target,
  };
}

function bookmark({ hash, searchParams }: URL) {
  if (
    ["#connected-accounts", "#community-accounts"].includes(hash) ||
    ["community", "prusa"].some((key) => searchParams.has(key))
  ) {
    return "connected-accounts";
  }
  if (hash === "#storage") return "storage";
  return cardBookmark(hash, settingsHelp);
}

/** Capture the original URL first. Back and reload must not replay account notices. */
export function cleanReturn(url: URL) {
  const clean = new URL(url);
  if (bookmark(url) === "connected-accounts") {
    clean.searchParams.set("category", "general");
    clean.hash = "connected-accounts";
  }
  for (const key of ["community", "prusa", "prusa_id"]) clean.searchParams.delete(key);
  return clean;
}

export function normalizeSettingsAddress(view: Window) {
  const clean = cleanReturn(new URL(view.location.href));
  if (clean.href !== view.location.href) view.history.replaceState(view.history.state, "", clean);
}

export function localSettingsAddress(view: Window, ingressPath: string, href: string) {
  const url = new URL(settingsHref(ingressPath, href), view.location.href);
  return url.origin === view.location.origin && url.pathname === `${ingressPath}/settings` ? url : undefined;
}

export function followSettingsLink(event: MouseEvent, navigate: (href: string) => boolean) {
  if (!plainActivation(event)) return;
  const anchor = ownWindowAnchor(event.target);
  if (anchor && navigate(anchor.href)) event.preventDefault();
}

function plainActivation(event: MouseEvent) {
  const modified = [event.metaKey, event.ctrlKey, event.shiftKey, event.altKey].some(Boolean);
  return !event.defaultPrevented && event.button === 0 && !modified;
}

function ownWindowAnchor(target: EventTarget | null) {
  const anchor = target instanceof Element ? target.closest("a[href]") : null;
  if (!(anchor instanceof HTMLAnchorElement) || anchor.hasAttribute("download")) return undefined;
  if (anchor.target && anchor.target !== "_self") return;
  return anchor;
}

export function categoryOfFocus(root: HTMLElement) {
  const focused = root.ownerDocument.activeElement;
  return focused instanceof HTMLAnchorElement && focused.matches(".settings-page-category")
    ? readSettingsAddress(new URL(focused.href)).category
    : undefined;
}

export function focusActiveCategory(root: HTMLElement) {
  if (root.isConnected) root.querySelector<HTMLElement>(".settings-page-category[aria-current]")?.focus();
}

/** Bookmark targets may arrive after an installed contribution finishes loading. */
export function revealBookmark(root: HTMLElement, id: string) {
  const signal = new AbortController();
  const find = new MutationObserver(focus);
  let size: ResizeObserver | undefined;
  function stop() {
    signal.abort();
    find.disconnect();
    size?.disconnect();
  }
  function focus() {
    const target = root.querySelector<HTMLElement>(`#${id}`);
    if (!target || target.closest("[hidden]")) return;
    find.disconnect();
    target.focus({ preventScroll: true });
    const reveal = () => target.scrollIntoView({ block: "start" });
    reveal();
    const columns = target.closest(".settings-page-columns");
    if (columns && typeof ResizeObserver !== "undefined") {
      size = new ResizeObserver(reveal);
      size.observe(columns);
    }
    target.addEventListener("blur", stop, { signal: signal.signal });
  }
  for (const event of ["pointerdown", "wheel", "keydown", "touchstart"]) {
    root.ownerDocument.defaultView?.addEventListener(event, stop, { signal: signal.signal, passive: true });
  }
  find.observe(root, { childList: true, subtree: true, attributes: true, attributeFilter: ["hidden"] });
  focus();
  return stop;
}
