export const browserOrigin = "http://localhost:4177";

export function sandboxOrigin() {
  if (process.env["PRISM3D_CONTRACT_USE_SANDBOX"] !== "1") return undefined;
  const project = process.env["COMPOSE_PROJECT_NAME"] ?? "";
  const port = process.env["PRISM3D_E2E_PORT"] ?? "";
  if (!/^prism3d-e2e-bundled-[a-f0-9]{8}$/.test(project) || !/^[1-9][0-9]{0,4}$/.test(port) || Number(port) > 65535) {
    throw new Error("PRISM3D_CONTRACT_USE_SANDBOX=1 requires the disposable sandbox from sh e2e/run.sh");
  }
  return `http://localhost:${port}`;
}

export function ownerApiOrigin() {
  const sandbox = sandboxOrigin();
  if (sandbox) return sandbox;
  const configured = process.env["PRISM3D_CONTRACT_API_ORIGIN"];
  if (!configured) return undefined;
  const url = new URL(configured);
  if (url.protocol !== "http:" || url.hostname !== "localhost" || url.origin !== configured || !url.port) {
    throw new Error("PRISM3D_CONTRACT_API_ORIGIN must be a disposable Sandbox origin: http://localhost:<port>");
  }
  return url.origin;
}
