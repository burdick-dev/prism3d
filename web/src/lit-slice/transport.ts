import type { FetchApi } from "../../../shared/web/src/runtime";
import { appHref, appPath, appRequest, isIngress, reportIngressDenial } from "../app-path";

/** Keep the same profile precondition and access-loss handling as the existing document. */
export const releaseFetch: FetchApi = async (address, init) => {
  const prefix = appHref("/").slice(0, -1);
  const path = prefix && address.startsWith(`${prefix}/`) ? address.slice(prefix.length) : address;
  // Runtime owners use a directory base. The existing fleet snapshot is its slashless root.
  const response = await appRequest(path === "/api/printers/" ? "/api/printers" : path, init);
  if (init.signal?.aborted || reportIngressDenial(response)) return response;
  if (!isIngress() && response.status === 401 && appPath() === "/settings") {
    // A section can refuse an operation even when the workshop session is current.
    window.dispatchEvent(new Event("prism3d:refresh-access"));
  }
  return response;
};
