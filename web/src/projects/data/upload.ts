import { newId } from "./id";

export function newSaveId() {
  return newId();
}

// Allow the service's 120 s upload and 180 s storage limits plus processing time.
export const saveTimeoutMs = 330_000;

export function upload(path: string, body: FormData, fallback: string) {
  return fetch(path, {
    method: "POST",
    headers: { "X-Prism3D-Upload": "1" },
    body,
    signal: AbortSignal.timeout(saveTimeoutMs),
  }).catch(() => {
    throw new Error(fallback);
  });
}
