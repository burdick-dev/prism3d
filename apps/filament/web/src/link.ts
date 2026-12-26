import { html, nothing } from "lit";
import { appHref } from "./app-path";
import { navigate } from "./data/location";

type LinkOptions = {
  /** Supply a row, navigation or action's own classes instead of the default text chip. */
  className?: string | undefined;
  current?: string | undefined;
  label?: string | undefined;
  accepts?: string | undefined;
  onClick?: ((event: MouseEvent) => void) | undefined;
};

export function link(href: string, content: unknown, options: LinkOptions = {}) {
  const classes = options.className?.split(/\s+/) ?? [];
  if (classes.includes("pill")) classes.push("filament-inventory-pill");
  function follow(event: MouseEvent) {
    options.onClick?.(event);
    if (event.defaultPrevented || event.button !== 0) return;
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    if (href !== "/filament" && !href.startsWith("/filament/")) return;
    event.preventDefault();
    navigate(href);
  }
  return html`<a href=${appHref(href)} class=${classes.join(" ") || "link-chip"}
    aria-current=${options.current ?? nothing} aria-label=${options.label ?? nothing}
    data-accepts=${options.accepts ?? nothing} @click=${follow}>${content}</a>`;
}
