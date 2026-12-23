import { appHref, isIngress } from "../../host/web/src/app-path";

export { appHref, appPath, isIngress } from "../../host/web/src/app-path";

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
