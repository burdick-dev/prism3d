import { BrowserRuntime, type FetchApi } from "@prism3d/shared/runtime";
import { fireEvent, screen, within } from "@testing-library/dom";
import type { StorageSettings } from "../../../settings/storage/data";
import { element } from "../settings";

const tag = "projects-settings";
if (!customElements.get(tag)) customElements.define(tag, element);

type SectionContext = NonNullable<element["settings"]>;
type SettingsSession = SectionContext["session"];

export const admin: SettingsSession = { epoch: 1, access: { role: "admin", profile: "admin-fixture", version: 1 } };
export const member: SettingsSession = {
  epoch: 2,
  access: { role: "member", profile: "member-fixture", version: 1, printer_ids: null },
};
export const project = { id: "desk-bracket", title: "Desk bracket", can_move: true, location_name: "Former NAS" };
export const reader = { id: "display-stand", title: "Display stand", can_move: false };

const ingressPath = "/fixture-ingress";
const prefix = `${ingressPath}/api/projects/`;
export const libraryPath = `${prefix}library`;
export const storagePath = `${prefix}storage/settings`;
export const workshopPath = `${prefix}revision-policies`;
export const locationPath = `${workshopPath}/locations/nas`;
export const projectPath = `${libraryPath}/desk-bracket/revision-policies`;
export const kinds = ["source", "exchange", "mesh", "print", "sliced", "document", "image", "other"];
export const manual = { capture: "manual", minutes: 30, retention: "all", amount: 10, presentation: "individual" };
export const scheduled = { ...manual, capture: "scheduled", minutes: 45, retention: "days", amount: 7 };
export const disclosure = { name: "Revision policies" };
export const save = { name: "Save policy" };
export const reset = { name: "Reset policy" };
export const reload = { name: "Reload policies" };

export function snapshot(revision: string, source = "default", policy = manual, kind = "source") {
  const defaults = Object.fromEntries(kinds.map((key) => [key, { source: "default", policy: manual }]));
  return { revision, policies: { ...defaults, [kind]: { source, policy } } };
}

const runtimes = new Set<BrowserRuntime>();
export function cleanup() {
  document.body.replaceChildren();
  for (const runtime of runtimes) runtime.setSession(null);
  runtimes.clear();
}

const storage: StorageSettings = {
  revision: "1",
  roots: ["Approved mount"],
  can_add_s3: false,
  locations: [
    {
      id: "nas",
      name: "Archive",
      kind: "filesystem",
      available: true,
      is_default: true,
      in_use: true,
      external: null,
      root: "Approved mount",
    },
  ],
};

export function mount(session = admin, locationReply?: Promise<Response>) {
  const routes = new Map<string, FetchApi>([
    [`GET ${workshopPath}`, async () => Response.json(snapshot("initial"))],
    [`GET ${libraryPath}`, async () => Response.json({ projects: [project, reader], storage_configured: true })],
    [`GET ${storagePath}`, async () => locationReply ?? Response.json(storage)],
    [
      `GET ${prefix}discover/settings`,
      async () =>
        Response.json({
          providers: [],
          default_provider: null,
          credentials_available: false,
          communities: [],
        }),
    ],
  ]);
  const requests: { readonly method: string; readonly url: string; readonly init: RequestInit }[] = [];
  const runtime = new BrowserRuntime({
    ingressPath,
    installed: [{ id: "projects", apiBase: "/api/projects/" }],
    fetch: async (url, init) => {
      const method = init.method ?? "GET";
      requests.push({ url, method, init });
      const route = routes.get(`${method} ${url}`);
      return route ? route(url, init) : new Response(null, { status: 404 });
    },
  });
  runtimes.add(runtime);
  runtime.setSession(session);
  const host = document.createElement(tag);
  if (!(host instanceof element)) throw new Error("Projects Settings did not register");
  const settings: SectionContext = {
    session,
    installed: [{ id: "projects", settingsSections: [tag] }],
    ingressPath,
    standaloneFilament: false,
    climate: false,
    invoiceAi: false,
    visible: true,
    policy: "open",
    returnUrl: new URL(`${ingressPath}/settings?category=projects`, "http://localhost"),
    reportAvailable() {},
    reportPolicy() {},
    navigate() {},
  };
  host.runtime = runtime;
  host.settings = settings;
  document.body.append(host);
  return {
    host,
    runtime,
    requests,
    revisionRequests: () => requests.filter(({ url }) => url === libraryPath || url.includes("/revision-policies")),
    route: (method: string, path: string, response: FetchApi) => routes.set(`${method} ${path}`, response),
    visible: (visible: boolean) => {
      host.settings = { ...(host.settings ?? settings), visible };
      return host.updateComplete;
    },
    useSession: (next: SettingsSession) => {
      runtime.setSession(next);
      host.settings = { ...(host.settings ?? settings), session: next };
      return host.updateComplete;
    },
  };
}

export async function open() {
  fireEvent.click(await screen.findByRole("button", disclosure));
  const form = within(await screen.findByRole("form", disclosure));
  const select = (name: string) => form.getByRole<HTMLSelectElement>("combobox", { name });
  const choose = (name: string, value: string) => fireEvent.change(select(name), { target: { value } });
  const number = (name: string) => form.getByRole<HTMLInputElement>("spinbutton", { name });
  const enter = (name: string, value: string) => fireEvent.input(number(name), { target: { value } });
  const button = (options: { readonly name: string }) => form.getByRole<HTMLButtonElement>("button", options);
  return { form, select, choose, number, enter, button };
}

export async function projectEditor() {
  const editor = await open();
  if (editor.form.queryByRole("combobox", { name: "Policy scope" })) editor.choose("Policy scope", "project");
  await editor.form.findByRole("option", { name: "Desk bracket · desk-bra" });
  editor.choose("Project", project.id);
  await editor.form.findByRole("combobox", { name: "Capture" });
  return editor;
}

export function body(init: RequestInit | undefined): unknown {
  return typeof init?.body === "string" ? JSON.parse(init.body) : null;
}
