export const browserOrigin = "http://localhost:4177";

export function ownerApiOrigin() {
  const configured = process.env["PRISM3D_CONTRACT_API_ORIGIN"];
  if (!configured) return undefined;
  const url = new URL(configured);
  if (url.protocol !== "http:" || url.hostname !== "localhost" || url.origin !== configured || !url.port) {
    throw new Error("PRISM3D_CONTRACT_API_ORIGIN must be a disposable Sandbox origin: http://localhost:<port>");
  }
  return url.origin;
}
