function sandboxUrl(port: number) {
  if (!Number.isInteger(port) || port < 1024 || port > 65535 || port === 8080 || port === 9090) {
    throw new Error("Expected a private Workshop sandbox port");
  }
  return `http://localhost:${port}`;
}

/** Choose the expected backend from the disposable runner, never from the databases we find. */
export function composedSandbox() {
  const project = process.env["COMPOSE_PROJECT_NAME"] ?? "";
  const port = Number(process.env["PRISM3D_E2E_PORT"]);
  const match = /^prism3d-e2e-composed(?:-(postgres|mixed))?-[a-f0-9]{8}$/.exec(project);
  if (!match) {
    throw new Error("Use tools.e2e.sandbox composed, composed-postgres, or composed-mixed to start a fresh Workshop.");
  }
  return { project, baseURL: sandboxUrl(port), backend: match[1] ?? "sqlite" };
}

export const reductions = ["without-projects", "without-workflow"] as const;

/** Direct local runs use the current project. Composed runs supply private sibling projects. */
export function reducedSandbox(name?: string) {
  const current = process.env["COMPOSE_PROJECT_NAME"] ?? "";
  const direct = reductions.find((value) => current.startsWith(`prism3d-e2e-${value}-`));
  const profile = reductions.find((value) => value === (name ?? direct));
  if (!profile) throw new Error("Expected a reduced Workshop profile");
  const prefix = `PRISM3D_E2E_${profile.toUpperCase().replace("-", "_")}`;
  const project = direct ? current : (process.env[`${prefix}_PROJECT`] ?? "");
  const port = Number(process.env[direct ? "PRISM3D_E2E_PORT" : `${prefix}_PORT`]);
  const disposable = new RegExp(`^prism3d-e2e-${profile}-[a-f0-9]{8}$`);
  if (!disposable.test(project)) {
    throw new Error(`Use tools.e2e.sandbox ${profile} or the composed Workshop runner.`);
  }
  const backend = direct ? "sqlite" : composedSandbox().backend;
  return { project, baseURL: sandboxUrl(port), backend, profile };
}
