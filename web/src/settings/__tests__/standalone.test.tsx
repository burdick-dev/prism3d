import { expect, test } from "bun:test";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { WorkshopAccess } from "../../access";
import { FilamentHost, selfHosted } from "../../filament/host";
import {
  anthropic,
  choicesPath,
  localModels,
  modelsPath,
  none,
  ollama,
  on,
} from "../invoice-models/__tests__/fixtures";
import { Settings } from "../settings";
import { climatePath, connectionPath, devicesPath, powerPath, revision, token, url } from "./home-assistant-fixtures";

const filament = "/settings?category=filament";
const clients = "/api/filament/clients";
const addresses = "/api/filament/spoolman/addresses";
const member = {
  id: "grace",
  name: "Grace",
  workshop_role: "member",
  printer_ids: null,
  access_version: 3,
  suspended: false,
  sign_ins: ["Sandbox"],
  passkeys: [],
};
const admin = { ...member, id: "ada", name: "Ada", workshop_role: "admin" };

function open({ path = "/settings", required = true, person = admin, host = selfHosted } = {}) {
  const api = fakeApi({
    "GET /api/session/permissions": {
      body: { role: person.workshop_role, profile: person.id, version: person.access_version, printer_ids: null },
    },
    "GET /api/people": { body: { you: person.id, people: [admin, member], invites: [] } },
    "GET /api/sign-in-policy": { body: { required } },
    "GET /api/identity-providers": { body: [] },
    "GET /api/sign-in": { body: { passkeys: true } },
    "GET /api/filament/trusted-proxies": { body: { proxies: [] } },
    "GET /api/filament/tailscale": { body: { connection: null } },
    "GET /api/filament/tailscale/devices": { body: { devices: null } },
    "GET /api/ai/providers": { body: { providers: [], keeps_keys: true } },
    [`GET ${connectionPath}`]: { body: { url: null, token_saved: false } },
    [`GET ${climatePath}`]: { body: { bindings: [] } },
    "GET /api/filament/places": { body: { places: [] } },
    [`GET ${choicesPath}`]: { body: none },
    [`GET ${clients}`]: { body: { clients: [] } },
    [`GET ${addresses}`]: { body: { addresses: [] } },
  });
  window.history.replaceState(null, "", path);
  render(
    <FilamentHost value={host}>
      <WorkshopAccess requireProfile>
        <Settings />
      </WorkshopAccess>
    </FilamentHost>,
  );
  return { api, user: userEvent.setup() };
}

function expectNoWorkshopServices(api: ReturnType<typeof fakeApi>) {
  for (const path of [
    "/api/printers",
    "/api/printers/display-preference",
    "/api/printers/camera-preferences",
    "/api/printers/recording-policy",
    "/api/connected-accounts/prusa",
    powerPath,
    `${connectionPath}/status`,
    "/api/projects/discover/settings",
    "/api/projects/storage/settings",
    "/api/projects/community-accounts/myminifactory",
    "/api/projects/revision-policies",
  ]) {
    expect(api.sent("GET", path)).toEqual([]);
  }
  const unavailable = /printer|camera|fleet|library|connected accounts/i;
  expect(screen.queryAllByText(unavailable).map((item) => item.textContent)).toEqual([]);
}

function categories() {
  return within(screen.getByRole("navigation", { name: "Settings categories" }));
}

function categoryNames() {
  return categories()
    .getAllByRole("link")
    .map((link) => link.textContent);
}

test("a self-hosted Admin keeps an optional connection draft and can connect and remove it", async () => {
  const { api, user } = open();
  const field = await screen.findByLabelText<HTMLInputElement>("Home Assistant URL");
  await user.type(field, url);
  await user.click(categories().getByRole("link", { name: "Filament" }));
  await user.click(categories().getByRole("link", { name: "General" }));
  expect(field.value).toBe(url);
  await user.type(screen.getByLabelText("Access token"), token);
  api.route(`PUT ${connectionPath}`, {
    body: { url, token_saved: true, revision, status: { state: "connected" } },
  });
  await user.click(screen.getByRole("button", { name: "Test and save" }));
  expect(await screen.findByText("Connected")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Add sensor" })).toBeTruthy();
  expect(screen.queryByText(token)).toBeNull();
  expectNoWorkshopServices(api);
  api.route(`DELETE ${connectionPath}`, { status: 204 });
  await user.click(screen.getByRole("button", { name: "Remove connection" }));
  const dialog = within(await screen.findByRole("alertdialog"));
  await user.click(dialog.getByRole("button", { name: "Remove connection" }));
  expect((await screen.findByLabelText<HTMLInputElement>("Home Assistant URL")).value).toBe("");
});

test("self-hosted disconnection keeps settings usable without mentioning plug controls", async () => {
  const { api } = open();
  api.route(`GET ${connectionPath}`, {
    body: { url, token_saved: true, revision, status: { state: "disconnected" } },
  });
  await screen.findByText("Disconnected");
  expect(screen.getByRole("button", { name: "Try now" })).toBeTruthy();
  expect(screen.queryByText(/plug controls/i)).toBeNull();
  expectNoWorkshopServices(api);
});

test("standalone Admin can change a role without loading printers or granting access to any", async () => {
  const { api, user } = open({ path: "/settings?category=printers" });
  await user.click(await screen.findByRole("button", { name: "Change access for Grace" }));
  expect(categoryNames()).toEqual(["General", "Filament"]);
  for (const name of ["Appearance", "People", "Sign-in", "Network", "Trusted proxies", "Tailscale"]) {
    expect(screen.getByRole("heading", { name })).toBeTruthy();
  }
  expect(screen.queryAllByRole("checkbox")).toHaveLength(0);
  expect(screen.getByRole("link", { name: /Give Filament an HTTPS address/ }).getAttribute("href")).toEndWith(
    "/docs/guides/filament-standalone.md",
  );
  expectNoWorkshopServices(api);
  const role = screen.getByLabelText("Filament role");
  await user.selectOptions(role, "admin");
  expect(screen.queryAllByText(/printer|equipment/i)).toHaveLength(0);
  await user.selectOptions(role, "member");
  api.route("PUT /api/people/grace/access", { status: 204 });
  await user.click(screen.getByRole("button", { name: "Save access" }));
  await screen.findByRole("button", { name: "Change access for Grace" });
  expect(nth(api.sent("PUT", "/api/people/grace/access"), 0).body).toEqual({
    role: "member",
    version: 3,
    printer_ids: [],
  });
  expectNoWorkshopServices(api);
});

test("standalone Member's Filament bookmark opens personal settings without Admin or workshop requests", async () => {
  const { api, user } = open({ person: member, path: filament });
  await screen.findByRole("heading", { name: "Invoice reading" });
  expect(categoryNames()).toEqual(["General", "Filament"]);
  expect(within(screen.getByRole("region", { name: "Invoice reading" })).getByText("Your profile")).toBeTruthy();
  expect(screen.queryByRole("heading", { name: /API clients|Spoolman/ })).toBeNull();
  const connect = await screen.findByRole("link", { name: "Connect a provider" });
  expect(connect.getAttribute("href")).toBe("/settings#ai-providers");
  connect.focus();
  await user.keyboard("{Enter}");
  const providers = screen.getByRole("region", { name: "AI providers" });
  expect(document.activeElement).toBe(providers);
  expect(within(providers).getByText("Your profile")).toBeTruthy();
  await screen.findByRole("button", { name: "Recovery code" });
  expect(screen.getByRole("heading", { name: "My devices" })).toBeTruthy();
  expect(screen.getByText(/Passkeys and recovery codes for your own profile/)).toBeTruthy();
  expect(screen.getByText(/set up by a Filament Admin/)).toBeTruthy();
  expect(screen.queryByRole("region", { name: "Home Assistant" })).toBeNull();
  expect(screen.getByRole("heading", { name: "Appearance" })).toBeTruthy();
  expect(screen.queryAllByText(/Ada|Change access|Create invite code|^Member$/)).toHaveLength(0);
  for (const path of [
    connectionPath,
    climatePath,
    devicesPath,
    "/api/sign-in-policy",
    "/api/sign-in",
    "/api/identity-providers",
    "/api/filament/trusted-proxies",
    "/api/filament/tailscale",
    "/api/filament/tailscale/devices",
    clients,
    addresses,
  ]) {
    expect(api.sent("GET", path)).toEqual([]);
  }
  expectNoWorkshopServices(api);
});

test("a profile change discards the previous Member’s provider draft and model choices", async () => {
  const { api, user } = open({ person: member, path: filament });
  api.route("GET /api/ai/providers", { body: { providers: [ollama], keeps_keys: true } });
  api.route(`GET ${choicesPath}`, { body: { preferred: on(ollama, "qwen3-vl"), backup: null } });
  api.route(`GET ${modelsPath(ollama)}`, { body: { models: localModels } });
  await screen.findByText("qwen3-vl");
  await user.click(categories().getByRole("link", { name: "General" }));
  await user.click(screen.getByRole("button", { name: "Add a provider" }));
  await user.click(screen.getByRole("button", { name: /^Anthropic/ }));
  await user.type(screen.getByLabelText("API key"), "example-draft");
  api.route("GET /api/session/permissions", {
    body: { role: "member", profile: "lin", version: member.access_version, printer_ids: null },
  });
  fireEvent(window, new Event("pageshow"));
  await waitFor(() => expect(screen.queryByLabelText("API key") === null).toBe(true));
  expect(screen.queryByText("qwen3-vl")).toBeNull();
  expect(api.sent("POST", "/api/ai/providers")).toEqual([]);
});

test("a Member on a host without AI has no empty Filament category or provider requests", async () => {
  const { api } = open({ person: member, path: filament, host: { ...selfHosted, invoiceAi: false } });
  await screen.findByRole("heading", { name: "My devices" });
  expect(categoryNames()).toEqual(["General"]);
  expect(screen.queryByRole("region", { name: "AI providers" })).toBeNull();
  expect(api.sent("GET", "/api/ai/providers")).toEqual([]);
  expect(api.sent("GET", choicesPath)).toEqual([]);
});

test("a Member can choose a shared service without a settings key, but cannot edit it", async () => {
  const { api, user } = open({ person: member });
  api.route("GET /api/ai/providers", { body: { providers: [ollama], keeps_keys: false } });
  api.route(`GET ${modelsPath(ollama)}`, { body: { models: localModels } });
  api.route(`PUT ${choicesPath}`, { body: { preferred: on(ollama, "qwen3-vl"), backup: null } });
  expect(await screen.findByText(/no settings key.*Admin/)).toBeTruthy();
  await user.click(screen.getByRole("button", { name: /Shared local service/ }));
  expect(screen.queryByRole("button", { name: /Edit connection|Remove provider/ })).toBeNull();
  await user.click(categories().getByRole("link", { name: "Filament" }));
  await user.click(await screen.findByRole("button", { name: "Choose a model" }));
  await user.click(await screen.findByRole("button", { name: /^qwen3-vl/ }));
  await screen.findByRole("button", { name: /^Preferred model.*qwen3-vl/ });
  expect(nth(api.sent("PUT", choicesPath), 0).body).toEqual({ preferred: { provider: ollama.id, model: "qwen3-vl" } });
});

test("a provider draft survives navigation, and the invoice picker sees a connection added or removed here", async () => {
  const { api, user } = open({ person: member, path: filament });
  await user.click(await screen.findByRole("link", { name: "Connect a provider" }));
  await user.click(screen.getByRole("button", { name: "Add a provider" }));
  await user.click(screen.getByRole("button", { name: /^Anthropic/ }));
  await user.type(screen.getByLabelText("API key"), "example-draft");
  await user.click(categories().getByRole("link", { name: "Filament" }));
  await user.click(await screen.findByRole("link", { name: "Connect a provider" }));
  expect(screen.getByLabelText<HTMLInputElement>("API key").value).toBe("example-draft");
  api.route("POST /api/ai/providers", { status: 201, body: anthropic });
  api.route("GET /api/ai/providers", { body: { providers: [anthropic], keeps_keys: true } });
  await user.click(screen.getByRole("button", { name: "Connect" }));
  await screen.findByText("Saved after a successful check");
  await user.click(categories().getByRole("link", { name: "Filament" }));
  await screen.findByRole("button", { name: "Choose a model" });
  await user.click(categories().getByRole("link", { name: "General" }));
  api.route(`DELETE /api/ai/providers/${anthropic.id}`, { status: 204 });
  api.route("GET /api/ai/providers", { body: { providers: [], keeps_keys: true } });
  await user.click(screen.getByRole("button", { name: "Remove provider" }));
  await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Remove provider" }));
  await screen.findByText(/No AI provider is connected/);
  await user.click(categories().getByRole("link", { name: "Filament" }));
  await screen.findByRole("link", { name: "Connect a provider" });
});

test("standalone Admin opens Filament directly and keeps a client draft across keyboard navigation", async () => {
  const { api, user } = open({ path: filament });
  await user.click(await screen.findByRole("button", { name: "Register a client" }));
  expect(screen.getAllByRole("heading", { level: 2 }).map((item) => item.textContent)).toEqual([
    "Invoice reading",
    "Filament API clients",
    "Spoolman-compatible API",
  ]);
  await user.type(screen.getByRole("textbox", { name: "Name" }), "Scale");
  await user.click(screen.getByRole("checkbox", { name: "Spools: read" }));
  categories().getByRole("link", { name: "General" }).focus();
  await user.keyboard("{Enter}");
  expect(window.location.search).toBe("");
  expect(screen.getByRole("heading", { name: "People" })).toBeTruthy();
  await user.keyboard("{Tab}{Enter}");
  expect(window.location.search).toBe("?category=filament");
  expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Name" }).value).toBe("Scale");
  expect(screen.getByRole("checkbox", { name: "Spools: read", checked: true })).toBeTruthy();
  expect(api.sent("POST", clients)).toEqual([]);
  expectNoWorkshopServices(api);
});

test("open mode explains API clients without probing them and keeps the Spoolman draft when sign-in changes", async () => {
  const { api, user } = open({ path: filament, required: false });
  await screen.findByRole("button", { name: "Add an address" });
  expect(screen.queryAllByRole("button", { name: "Register a client" })).toHaveLength(0);
  expect(api.sent("GET", clients)).toEqual([]);
  expect(await screen.findByText(/API clients need sign-in/)).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Add an address" }));
  await user.type(screen.getByRole("textbox", { name: "Address" }), "192.0.2.1");
  expectNoWorkshopServices(api);
  await user.click(categories().getByRole("link", { name: "General" }));
  api.route("POST /api/sign-in-policy", { status: 204 });
  await user.click(screen.getByRole("switch", { name: "Require sign-in", checked: false }));
  await user.click(categories().getByRole("link", { name: "Filament" }));
  expect(await screen.findByRole("button", { name: "Register a client" })).toBeTruthy();
  expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Address" }).value).toBe("192.0.2.1");
  expect(api.sent("POST", addresses)).toEqual([]);
});

test("a failed policy read explains the problem without assuming open mode or blocking Spoolman", async () => {
  const { api, user } = open({ path: filament });
  api.route("GET /api/sign-in-policy", { status: 503 });
  expect(await screen.findByText(/Could not check whether sign-in is required/)).toBeTruthy();
  expect(api.sent("GET", clients)).toEqual([]);
  await user.click(await screen.findByRole("button", { name: "Add an address" }));
  expect(screen.getByRole("textbox", { name: "Address" })).toBeTruthy();
});

test("missing responses from configured standalone services are errors, not a different host", async () => {
  const { api, user } = open({ path: filament });
  for (const path of [clients, addresses, "/api/filament/trusted-proxies", "/api/filament/tailscale"]) {
    api.route(`GET ${path}`, { status: 404 });
  }
  expect(await screen.findByText(/API clients could not be read/)).toBeTruthy();
  expect(screen.getByText(/addresses could not be read/)).toBeTruthy();
  expect(categoryNames()).toEqual(["General", "Filament"]);
  await user.click(categories().getByRole("link", { name: "General" }));
  expect(screen.getByText(/Trusted proxies could not be read/)).toBeTruthy();
  expect(screen.getByText(/Tailscale's settings could not be read/)).toBeTruthy();
});

test("an expired standalone session returns to Filament after sign-in", async () => {
  const { api } = open({ path: filament });
  api.route(`GET ${clients}`, { status: 401 });
  await waitFor(() => expect(api.navigations()).toContain(`/login?next=${encodeURIComponent(filament)}`));
});
