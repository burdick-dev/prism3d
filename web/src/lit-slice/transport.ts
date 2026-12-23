import type { FetchApi } from "../../../shared/web/src/runtime";
import { appHref, appPath, appRequest, isIngress, reportIngressDenial } from "../app-path";
import { loginPath } from "../sign-in/flow";

/** Keep the same profile precondition and access-loss handling as the existing document. */
export const releaseFetch: FetchApi = async (address, init) => {
  const prefix = appHref("/").slice(0, -1);
  const path = prefix && address.startsWith(`${prefix}/`) ? address.slice(prefix.length) : address;
  const response = await appRequest(path, init);
  if (init.signal?.aborted || reportIngressDenial(response)) return response;
  if (!isIngress() && response.status === 401 && appPath() === "/settings") {
    const { search, hash } = window.location;
    window.location.assign(loginPath(`/settings${search}${hash}`));
  }
  return response;
};
