/** Only the entry document selects the host and supplies its validated ingress path. */
export function isIngress(page = document): boolean {
  return page.documentElement.dataset["filamentHost"] === "home-assistant";
}

function ingressPath(page: Document): string {
  return isIngress(page) ? (page.documentElement.dataset["ingressPath"] ?? "") : "";
}

/** Logical pathname for routing, without a session-specific ingress prefix. */
export function appPath(page = document): string {
  const { pathname } = page.location;
  const prefix = ingressPath(page);
  if (pathname === prefix) return "/";
  return pathname.startsWith(`${prefix}/`) ? pathname.slice(prefix.length) : pathname;
}

/** Translate root-relative paths at the browser boundary. Leave external URLs and fragments alone. */
export function appHref(href: string, page = document): string {
  const prefix = ingressPath(page);
  if (!prefix || !href.startsWith("/") || href.startsWith("//")) return href;
  if (href.startsWith(`${prefix}/`) || href.split(/[?#]/, 1)[0] === prefix) return href;
  return prefix + href;
}

export function loginPath(next: string): string {
  return `/login?next=${encodeURIComponent(next)}`;
}
