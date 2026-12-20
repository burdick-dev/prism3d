import { newId } from "./id";

export function newSaveId() {
  return newId();
}

// Allow the service's 120 s upload and 180 s storage limits plus processing time.
export const saveTimeoutMs = 330_000;
export const importScopeHeader = "X-Prism3D-Import-Scope";

export function upload(
  path: string,
  body: FormData | string,
  fallback: string,
  scope?: string,
  timeout = saveTimeoutMs,
) {
  const headers = new Headers({ "X-Prism3D-Upload": "1" });
  if (typeof body === "string") headers.set("Content-Type", "application/json");
  if (scope) headers.set(importScopeHeader, scope);
  return fetch(path, {
    method: "POST",
    headers,
    body,
    signal: AbortSignal.timeout(timeout),
  }).catch(() => {
    throw new Error(fallback);
  });
}
