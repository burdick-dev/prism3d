import type { AnchorHTMLAttributes, MouseEvent } from "react";
import { type ImportContext, navigateProjects } from "./location";

/** Internal Projects links enhance plain navigation without changing new-tab clicks. */
export function ProjectLink({
  href,
  importContext,
  ...props
}: AnchorHTMLAttributes<HTMLAnchorElement> & { href: string; importContext?: ImportContext }) {
  function follow(event: MouseEvent<HTMLAnchorElement>) {
    const modified = [event.metaKey, event.ctrlKey, event.shiftKey, event.altKey].some(Boolean);
    if (event.defaultPrevented || event.button !== 0 || modified) return;
    event.preventDefault();
    navigateProjects(href, false, importContext);
  }
  return <a {...props} href={href} onClick={follow} />;
}
