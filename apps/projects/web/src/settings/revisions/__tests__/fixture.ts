import { BrowserRuntime, type FetchApi, type Session } from "@prism3d/shared/runtime";
import { fireEvent, screen, within } from "@testing-library/dom";
import { LitElement } from "lit";
import { RevisionPolicies, type StorageLocation } from "../panel";

const tag = "projects-revision-test";

class RevisionHost extends LitElement {
  static override properties = {
    visible: { attribute: false },
    locations: { attribute: false },
  };

  declare visible: boolean;
  declare locations: readonly StorageLocation[] | undefined;
  runtime: BrowserRuntime | undefined;
  private readonly policies = new RevisionPolicies(this);

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate() {
    this.policies.use(this.visible ? this.runtime : undefined);
  }

  protected override render() {
    return this.policies.render(this.locations);
  }
}

customElements.define(tag, RevisionHost);

export const admin: Session = { epoch: 1, access: { role: "admin", profile: "admin-fixture", version: 1 } };
export const member: Session = {
  epoch: 2,
  access: { role: "member", profile: "member-fixture", version: 1, printer_ids: null },
};
export const project = { id: "desk-bracket", title: "Desk bracket", can_move: true, location_name: "Former NAS" };
export const reader = { id: "display-stand", title: "Display stand", can_move: false };
export const location = { id: "nas", name: "Archive" };

export const prefix = "/fixture-ingress/api/projects/";
export const libraryPath = `${prefix}library`;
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

export function mount(session = admin, { waitForLocations = false } = {}) {
  const routes = new Map<string, FetchApi>([
    [`GET ${workshopPath}`, async () => Response.json(snapshot("initial"))],
    [`GET ${libraryPath}`, async () => Response.json({ projects: [project, reader], storage_configured: true })],
  ]);
  const requests: { readonly method: string; readonly url: string; readonly init: RequestInit }[] = [];
  const runtime = new BrowserRuntime({
    ingressPath: "/fixture-ingress",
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
  if (!(host instanceof RevisionHost)) throw new Error("Revision policy test host is not registered");
  host.runtime = runtime;
  host.visible = true;
  host.locations = waitForLocations ? undefined : session.access.role === "admin" ? [location] : [];
  document.body.append(host);
  return {
    host,
    runtime,
    requests,
    route: (method: string, path: string, response: FetchApi) => routes.set(`${method} ${path}`, response),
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
