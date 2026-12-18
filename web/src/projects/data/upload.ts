/** Use secure randomness for a version 4 UUID even on local installations served over HTTP. */
export function newSaveId() {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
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
