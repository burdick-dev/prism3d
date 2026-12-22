/** Only the server's entry document selects the host and supplies its validated ingress path. */
export function isIngress(): boolean {
  return document.documentElement.dataset["filamentHost"] === "home-assistant";
}

function ingressPath(): string {
  return isIngress() ? (document.documentElement.dataset["ingressPath"] ?? "") : "";
}

/** The logical pathname used by the router, never the session-specific ingress prefix. */
export function appPath(): string {
  const { pathname } = window.location;
  const prefix = ingressPath();
  if (pathname === prefix) return "/";
  return pathname.startsWith(`${prefix}/`) ? pathname.slice(prefix.length) : pathname;
}

/** Translate root-relative app paths at the browser boundary. Leave external URLs and fragments alone. */
export function appHref(href: string): string {
  const prefix = ingressPath();
  if (!prefix || !href.startsWith("/") || href.startsWith("//")) return href;
  if (href.startsWith(`${prefix}/`) || href.split(/[?#]/, 1)[0] === prefix) return href;
  return prefix + href;
}

let displayedProfile: string | undefined;

/** Bind drafts and automatic retries to the profile that opened the editor. */
export function displayProfile(profile: string | undefined) {
  displayedProfile = profile;
}

export function appRequest(path: string, init?: RequestInit) {
  const href = appHref(path);
  if (!displayedProfile || !path.startsWith("/api/")) return fetch(href, init);
  const headers = new Headers(init?.headers);
  headers.set("X-Filament-If-Profile", displayedProfile);
  return fetch(href, { ...init, headers });
}

/** An ordinary role refusal or upstream outage does not invalidate the person's access. */
export function reportIngressDenial(response: Response): boolean {
  if (!isIngress()) return false;
  const { status, headers } = response;
  const denied = (status === 403 || status === 503) && headers.get("X-Filament-Access") === "denied";
  if (status !== 401 && !denied) return false;
  window.dispatchEvent(new CustomEvent("prism3d:ingress-denied", { detail: status }));
  return true;
}
