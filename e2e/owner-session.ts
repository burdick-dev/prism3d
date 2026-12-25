import { type BrowserContext, test as playwright } from "@playwright/test";

export const ownerState = "PRISM3D_E2E_OWNER_STORAGE";

export function ownerSandbox() {
  const project = process.env["COMPOSE_PROJECT_NAME"] ?? "";
  if (/^prism3d-e2e-standalone-[a-f0-9]{8}$/.test(project)) {
    return sandbox("filament", process.env["FILAMENT_STANDALONE_PORT"], process.env["FILAMENT_SETUP_CODE"]);
  }
  if (/^prism3d-e2e-projects-[a-f0-9]{8}$/.test(project)) {
    return sandbox("projects", process.env["PROJECTS_E2E_PORT"], process.env["PROJECTS_SETUP_CODE"]);
  }
  if (/^prism3d-e2e-printers-[a-f0-9]{8}$/.test(project)) {
    return sandbox("printers", process.env["PRISM3D_E2E_PORT"], process.env["PRINTERS_SETUP_CODE"]);
  }
  throw new Error("Use an official disposable Filament, Projects or Printers owner runner");
}

function sandbox(owner: "filament" | "projects" | "printers", port: string | undefined, code: string | undefined) {
  const number = Number(port);
  if (!port || !/^[0-9]+$/.test(port) || number < 1024 || number > 65535 || !code) {
    throw new Error(`No verified local ${owner} sandbox port or setup code`);
  }
  return { owner, baseURL: `http://localhost:${port}`, code };
}

// A saved external thumbnail or listing must not escape the sandbox.
// A scenario can supply a newer route for its explicit provider fixture.
export async function restrictToOwner(context: BrowserContext) {
  const { baseURL } = ownerSandbox();
  await context.route(
    (url) => (url.protocol === "http:" || url.protocol === "https:") && url.origin !== baseURL,
    (route) => route.abort(),
  );
}

export const test = playwright.extend({
  async context({ context }, use) {
    await restrictToOwner(context);
    await use(context);
  },
  // The disposable Admin's cookie lives only in the test processes, never on disk.
  async storageState({ baseURL }, use) {
    const state = process.env[ownerState];
    if (!state || baseURL !== ownerSandbox().baseURL) {
      throw new Error("The standalone owner setup didn't provide a session for this sandbox");
    }
    await use(JSON.parse(state));
  },
});
