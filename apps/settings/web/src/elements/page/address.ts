import { settingsHref } from "../../../../../../shared/web/src/settings";

export const ownerCategories = [
  { id: "printers", label: "Printers", section: "printers-settings" },
  { id: "filament", label: "Filament", section: "filament-settings" },
  { id: "projects", label: "Library", section: "projects-settings" },
] as const;
export const categories = [{ id: "general", label: "General" }, ...ownerCategories] as const;
export type Category = (typeof categories)[number]["id"];
export type OwnerCategory = (typeof ownerCategories)[number];
export type Target = "connected-accounts" | "ai-providers";

export function categoryHref(ingressPath: string, category: Category) {
  return settingsHref(ingressPath, category === "general" ? "/settings" : `/settings?category=${category}`);
}

export function readSettingsAddress(url: URL) {
  const target = bookmark(url);
  const requested = target ? "general" : url.searchParams.get("category");
  return {
    category: categories.find(({ id }) => id === requested)?.id ?? "general",
    overlays: !target && url.searchParams.get("view") === "overlays",
    target,
  };
}

function bookmark({ hash, searchParams }: URL): Target | undefined {
  if (
    ["#connected-accounts", "#community-accounts"].includes(hash) ||
    ["community", "prusa"].some((key) => searchParams.has(key))
  ) {
    return "connected-accounts";
  }
  if (hash === "#ai-providers") return "ai-providers";
  return undefined;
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
