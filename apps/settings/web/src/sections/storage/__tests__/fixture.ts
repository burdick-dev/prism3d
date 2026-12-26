import { expect } from "bun:test";
import { BrowserRuntime } from "@prism3d/shared/runtime";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import { fakeApi, resetFakeApi } from "../../../../../../../shared/web/__tests__/fake-api";
import type { SectionContext, SettingsSession } from "../../../../../../../shared/web/src/settings";
import type { Capacity, Destination, Policy, StorageSettings } from "../api";
import { SettingsStorage } from "../section";

export { click, enter, submit } from "../../sign-in/__tests__/fixture";

export const capacity: Capacity = {
  charged_bytes: "85899345920",
  pending_bytes: "4294967296",
  available_bytes: "21474836480",
  free_bytes: "128849018880",
  quota_bytes: "107374182400",
  admin_quota_bytes: "107374182400",
  deployment_limit_bytes: null,
  warning: { kind: "percent", value: 20 },
  low: true,
};
export const local: Destination = {
  id: "disk",
  name: "Workshop disk",
  kind: "local",
  health: "available",
  revision: "a",
  removable: false,
  capacity,
};
export const bucket: Destination = {
  ...local,
  id: "bucket",
  name: "Archive",
  kind: "s3",
  revision: "b",
  removable: true,
  capacity: {
    ...capacity,
    free_bytes: null,
    deployment_limit_bytes: "107374182400",
    admin_quota_bytes: null,
    warning: { kind: "off" },
    low: null,
  },
};
export const mount: Destination = {
  ...local,
  id: "share",
  name: "Shared drive",
  kind: "mount",
  health: "unavailable",
  capacity: null,
};
export const policy: Policy = {
  id: "rule",
  name: "Long term",
  revision: "v4",
  initial_id: local.id,
  transition: { destination_id: bucket.id, trigger: "age_seconds", value: "2592000" },
};
export const data: StorageSettings = {
  suggestion: null,
  projects: { revision: "projects-2", default_id: local.id },
  roots: ["media", "backup"],
  can_add_s3: true,
  locations: [local, bucket, mount],
  policies: [policy],
};
export const member: SettingsSession = {
  epoch: 3,
  access: { role: "member", profile: "tom", version: 8, printer_ids: [] },
};
export const path = "/api/projects/storage/admin";
let current: BrowserRuntime | undefined;

export function open(body: unknown = data, input: Partial<SectionContext> = {}) {
  const session = input.session ?? { epoch: 2, access: { role: "admin", profile: "jane", version: 1 } };
  const installed = input.installed ?? ["projects", "filament", "printers"].map((id) => ({ id, settingsSections: [] }));
  const projects = installed.some(({ id }) => id === "projects");
  const ingressPath = input.ingressPath ?? "";
  const endpoint = ingressPath + (projects ? path : "/api/storage/admin");
  const api = fakeApi({
    [`GET ${endpoint}`]: { body },
    [`PUT ${endpoint}`]: { status: 204 },
  });
  const runtime = new BrowserRuntime({
    installed: [{ id: "host", apiBase: "/api/" }, ...installed.map(({ id }) => ({ id, apiBase: `/api/${id}/` }))],
    ingressPath,
  });
  runtime.setSession(session);
  current = runtime;
  const element = new SettingsStorage();
  element.runtime = runtime;
  const settings: SectionContext = {
    session,
    installed,
    ingressPath,
    visible: true,
    standaloneFilament: false,
    climate: false,
    invoiceAi: false,
    policy: "required",
    returnUrl: new URL(location.href),
    reportAvailable() {},
    reportPolicy() {},
    navigate() {},
    ...input,
  };
  element.settings = settings;
  document.body.append(element);
  const writes = () => api.sent("PUT", endpoint).map(({ body }) => body);
  return { api, runtime, element, settings, writes };
}

export function cleanup() {
  document.body.replaceChildren();
  current?.setSession(null);
  resetFakeApi();
}

export function pick(name: string, value: string) {
  fireEvent.change(screen.getByRole("combobox", { name }), { target: { value } });
}

export async function radio(name: string) {
  fireEvent.click(await screen.findByRole("radio", { name }));
  await screen.findByRole("radio", { name, checked: true });
}

export async function failed(code: string) {
  await waitFor(() => expect(screen.getByRole("alert").dataset["code"]).toBe(code));
}

export async function state(state: string) {
  await waitFor(() => expect(screen.getAllByRole("status").some((item) => item.dataset["state"] === state)).toBe(true));
}
