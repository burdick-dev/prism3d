import { runtimeFor } from "@prism3d/shared/runtime";
import { appPath, isIngress, loginPath } from "./app-path";

/** Release membership is configured; a service failure does not change it. */
export function capabilities(page = document) {
  const runtime = runtimeFor(page);
  const printers = Boolean(runtime.apiBase("printers"));
  const host = Boolean(runtime.apiBase("host"));
  return {
    product: printers ? ("prism3d" as const) : ("filament" as const),
    identity: isIngress(page) ? ("home-assistant" as const) : ("local" as const),
    printers,
    climate: host,
    invoiceAi: host,
  };
}

export function access(page = document) {
  return runtimeFor(page).session?.access ?? { role: "guest" as const };
}

export function signInHere(page = document) {
  return loginPath(appPath(page) + page.location.search + page.location.hash);
}
