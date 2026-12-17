import type { AnchorHTMLAttributes, MouseEvent } from "react";
import { navigateProjects } from "./location";

/** Internal Projects links enhance plain navigation without changing new-tab clicks. */
export function ProjectLink({ href, ...props }: AnchorHTMLAttributes<HTMLAnchorElement> & { href: string }) {
  function follow(event: MouseEvent<HTMLAnchorElement>) {
    if (
      event.defaultPrevented ||
      event.button !== 0 ||
      event.metaKey ||
      event.ctrlKey ||
      event.shiftKey ||
      event.altKey
    ) {
      return;
    }
    event.preventDefault();
    navigateProjects(href);
  }
  return <a {...props} href={href} onClick={follow} />;
}
