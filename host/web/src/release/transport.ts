import type { FetchApi } from "../../../../shared/web/src/runtime";
import { appHref, appPath, isIngress } from "../app-path";
import { loginPath } from "../sign-in/flow";
import { appRequest, reportIngressDenial } from "./requests";

function logicalAddress(address: string) {
  const prefix = appHref("/").slice(0, -1);
  const path = prefix && address.startsWith(`${prefix}/`) ? address.slice(prefix.length) : address;
  // Runtime owners use a directory base. The existing fleet snapshot is its slashless root.
  return path === "/api/printers/" ? "/api/printers" : path;
}

/** Keep the profile precondition and access-loss handling of the release document. */
export const releaseFetch: FetchApi = async (address, init) => {
  const logical = logicalAddress(address);
  const response = await appRequest(logical, init);
  if (init.signal?.aborted || reportIngressDenial(response)) return response;
  if (response.status === 401 && appPath() === "/" && lostWorkshopAccess(logical, init.method)) {
    const { pathname, search, hash } = window.location;
    window.location.assign(loginPath(pathname + search + hash));
  }
  if (!isIngress() && response.status === 401 && appPath() === "/settings") {
    // A section can refuse an operation even when the workshop session is current.
    window.dispatchEvent(new Event("prism3d:refresh-access"));
  }
  return response;
};

function lostWorkshopAccess(path: string, method?: string) {
  if (path === "/api/printers") return true;
  if (method !== "DELETE" && method !== "POST") return false;
  return (
    /^\/api\/printers\/[^/]+(?:\/(?:controls|plate-cleared))?$/.test(path) && path !== "/api/printers/prusa-connect"
  );
}
