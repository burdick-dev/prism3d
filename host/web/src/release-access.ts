import { type Access, type BrowserRuntime, type FetchApi, readAccess } from "@prism3d/shared/runtime";
import { appHref, appPath, isIngress, loginPath } from "./app-path";

export type FailureStatus = 401 | 403 | 503;

function currentLogin() {
  return loginPath(appPath() + location.search + location.hash);
}

export function accessTransport(denied: (status: FailureStatus) => void, access: () => Access | undefined): FetchApi {
  return async (address, init) => {
    const ingress = isIngress();
    const headers = new Headers(init.headers);
    const verified = access();
    if (ingress && verified && verified.role !== "guest") headers.set("X-Filament-If-Profile", verified.profile);
    const response = await fetch(address, { ...init, headers });
    if (init.signal?.aborted) return response;
    const { status } = response;
    const rejected = response.headers.get("X-Filament-Access") === "denied";
    if (ingress && (status === 401 || (rejected && (status === 403 || status === 503)))) denied(status);
    if (!ingress && status === 401 && appPath() === "/settings") {
      window.dispatchEvent(new Event("prism3d:refresh-access"));
    }
    return response;
  };
}

export function trackAccess(
  runtime: BrowserRuntime,
  view: { show(access: Access): void; failed(status: FailureStatus, retry: () => void): void; replaced?(): void },
  profileRequired: boolean,
) {
  let active: AbortController | undefined;
  let last: string | undefined;
  const ingress = isIngress();

  function failed(status: FailureStatus) {
    active?.abort();
    // A local verification outage hides the existing visit until it can be
    // rechecked; unlike a denial it does not establish a new or ended session.
    if (ingress || status !== 503) runtime.setSession(null);
    if (status === 401 && !ingress) location.assign(currentLogin());
    view.failed(status, refresh);
  }

  function show(access: Access) {
    const identity = JSON.stringify(access);
    if (last !== undefined && identity !== last) {
      runtime.setSession(null);
      view.replaced?.();
      location.reload();
      return;
    }
    last = identity;
    runtime.setSession({ epoch: 0, access });
    view.show(access);
  }

  function refresh() {
    active?.abort();
    const pending = new AbortController();
    active = pending;
    void readAccess(appHref("/").slice(0, -1), pending.signal, { requireProfile: profileRequired }).then(
      (result) => {
        if (pending.signal.aborted) return;
        if ("access" in result) show(result.access);
        else failed(result.status);
      },
      () => {},
    );
  }

  const refreshEvents = ["focus", "pageshow", "prism3d:refresh-access"];
  for (const event of refreshEvents) window.addEventListener(event, refresh);
  const timer = window.setInterval(refresh, 30_000);
  function dispose() {
    active?.abort();
    runtime.setSession(null);
    window.clearInterval(timer);
    for (const event of refreshEvents) window.removeEventListener(event, refresh);
    window.removeEventListener("pagehide", close);
  }
  function close(event: PageTransitionEvent) {
    if (!event.persisted) dispose();
  }
  window.addEventListener("pagehide", close);
  refresh();
  return { deny: failed, dispose };
}
