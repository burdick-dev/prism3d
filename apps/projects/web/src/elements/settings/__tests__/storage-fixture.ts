import { BrowserRuntime, type FetchApi } from "@prism3d/shared/runtime";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import type { SettingsSession } from "../../../../../../../shared/web/src/settings";
import type { StorageLocation, StorageSettings } from "../../../settings/storage/data";
import { element } from "../settings";

if (!customElements.get("projects-settings")) customElements.define("projects-settings", element);

const runtimes: BrowserRuntime[] = [];
export function cleanup() {
  document.body.replaceChildren();
  for (const runtime of runtimes.splice(0)) runtime.setSession(null);
}

export const bundled: StorageLocation = {
  id: "local",
  name: "Workshop Library",
  kind: "bundled",
  available: true,
  is_default: true,
  in_use: true,
  external: null,
  root: null,
};
export const folder: StorageLocation = {
  ...bundled,
  id: "files",
  name: "Design Archive",
  kind: "filesystem",
  root: "NAS mount",
  is_default: false,
  in_use: false,
};
export const destination = { endpoint: null, bucket: "workshop-files", region: "us-east-1" };
export const credentials = { access_key_id: "fixture-id", secret_access_key: "fixture-secret" };
export const external: StorageLocation = {
  ...bundled,
  id: "cloud",
  name: "Offsite Storage",
  kind: "external",
  external: destination,
  available: false,
  is_default: false,
};
export const settings: StorageSettings = {
  revision: "initial",
  can_add_s3: true,
  roots: ["Server disk", "NAS mount"],
  locations: [bundled],
};

export const ingress = "/workshop";
export const storagePath = `${ingress}/api/projects/storage/settings`;

type Answer = (input: RequestInit) => Response | Promise<Response>;
export function mountStorage(read: Answer, write: Answer = () => new Response(null, { status: 405 })) {
  const calls: unknown[] = [];
  let saved: Response | undefined;
  const fetch: FetchApi = async (url, init) => {
    if (url === `${ingress}/api/projects/discover/settings`) {
      return Response.json({ providers: [], communities: [], credentials_available: false });
    }
    if (url !== storagePath) return new Response(null, { status: 404 });
    if (init.method !== "PUT") return saved?.clone() ?? read(init);
    if (typeof init.body === "string") calls.push(JSON.parse(init.body));
    const response = await write(init);
    if (response.ok) saved = response.clone();
    return response;
  };
  const runtime = new BrowserRuntime({
    installed: [{ id: "projects", apiBase: "/api/projects/" }],
    ingressPath: ingress,
    fetch,
  });
  const session: SettingsSession = { epoch: 1, access: { role: "admin", profile: "fixture", version: 1 } };
  runtime.setSession(session);
  runtimes.push(runtime);
  const tag = new element();
  tag.runtime = runtime;
  tag.settings = {
    session,
    installed: [{ id: "projects", settingsSections: ["projects-settings"] }],
    ingressPath: ingress,
    standaloneFilament: false,
    climate: false,
    invoiceAi: false,
    visible: true,
    policy: "open",
    returnUrl: new URL(`${ingress}/settings?category=projects`, "http://localhost"),
    reportAvailable() {},
    reportPolicy() {},
    navigate() {},
  };
  document.body.append(tag);
  return { tag, runtime, calls };
}

export async function storageRegion() {
  return within(await screen.findByRole("region", { name: "Storage locations" }));
}

export type Region = Awaited<ReturnType<typeof storageRegion>>;

export async function add(storage: Region) {
  await submit(storage, "Add location");
  return within(await storage.findByRole("dialog", { name: "Connect a storage location" }));
}

export async function manage(storage: Region, name: string, action = "Manage") {
  const row = within(await storage.findByRole("group", { name }));
  await submit(row, action);
  return within(await storage.findByRole("dialog", { name: `Manage ${name}` }));
}

export function fill(view: Region, label: string, value: string) {
  fireEvent.input(view.getByLabelText(label), { target: { value } });
}

export function enterCredentials(view: Region) {
  fill(view, "Access key ID", credentials.access_key_id);
  fill(view, "Secret access key", credentials.secret_access_key);
}

export async function submit(view: Region, name = "Test and save") {
  const action = await view.findByRole("button", { name });
  await waitFor(() => {
    if (action.hasAttribute("disabled")) throw new Error(`${name} is disabled`);
  });
  action.focus();
  action.click();
}
