import type { AnchorHTMLAttributes, MouseEvent } from "react";
import { appHref } from "../app-path";
import { navigate } from "./data/location";

/**
 * A link to another page of the filament app. A plain click changes the page in place; a click
 * that opens a new tab or window is left to the browser.
 */
export function Link({ href, onClick, ...props }: AnchorHTMLAttributes<HTMLAnchorElement> & { href: string }) {
  function follow(event: MouseEvent<HTMLAnchorElement>) {
    onClick?.(event);
    if (event.defaultPrevented || event.button !== 0) return;
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    navigate(href);
  }
  return <a href={appHref(href)} onClick={follow} {...props} />;
}
