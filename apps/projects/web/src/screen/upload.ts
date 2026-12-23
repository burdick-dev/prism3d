import type { RequestContext } from "@prism3d/shared/runtime";
import { newId } from "./id";

export const newSaveId = newId;
export const importScopeHeader = "X-Prism3D-Import-Scope";

// Allow the service's 120 s upload and 180 s storage limits plus processing time.
export const saveTimeoutMs = 330_000;

export function upload(
  context: RequestContext,
  path: string,
  body: FormData | string,
  fallback: string,
  scope?: string,
  timeout = saveTimeoutMs,
) {
  const headers = new Headers({ "X-Prism3D-Upload": "1" });
  if (typeof body === "string") headers.set("Content-Type", "application/json");
  if (scope) headers.set(importScopeHeader, scope);
  return context.request(path, { method: "POST", headers, body, signal: AbortSignal.timeout(timeout) }).catch(() => {
    context.signal.throwIfAborted();
    throw new Error(fallback);
  });
}
