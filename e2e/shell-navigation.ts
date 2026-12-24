import type { Locator } from "@playwright/test";

/** Where each link in a navigation leads, in the order they are listed. */
export function destinations(nav: Locator) {
  return nav.getByRole("link").evaluateAll((links: HTMLAnchorElement[]) => links.map((link) => link.pathname));
}
