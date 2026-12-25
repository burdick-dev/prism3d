/** Choose the expected backend from the disposable runner, never from the databases we find. */
export function composedSandbox() {
  const project = process.env["COMPOSE_PROJECT_NAME"] ?? "";
  const port = Number(process.env["PRISM3D_E2E_PORT"]);
  const match = /^prism3d-e2e-composed(?:-(postgres|mixed))?-[a-f0-9]{8}$/.exec(project);
  if (!match || !Number.isInteger(port) || port < 1024 || port > 65535) {
    throw new Error("Use tools.e2e.sandbox composed, composed-postgres, or composed-mixed to start a fresh Workshop.");
  }
  return { project, baseURL: `http://localhost:${port}`, backend: match[1] ?? "sqlite" };
}
