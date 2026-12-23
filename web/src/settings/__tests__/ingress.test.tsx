import { afterEach, expect, test } from "bun:test";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect, useRef } from "react";
import { showAccessFailure } from "../../../../host/web/src/filament/access-failure";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { setReleaseFixture } from "../../__tests__/release-fixture";
import { type AccessFailure, WorkshopAccess } from "../../access";
import { FilamentHost, filamentHost } from "../../legacy-host";
import { LitSettings } from "../../lit-slice/settings-route";
import { Shell } from "../../shell";
import { choicesPath, localModels, modelsPath, none, ollama, on } from "../invoice-models/__tests__/fixtures";
import { climatePath, connectionPath, devicesPath, powerPath } from "./home-assistant-fixtures";

const prefix = "/api/hassio_ingress/opaque";
const permissions = `GET ${prefix}/api/session/permissions`;
const providers = `${prefix}/api/ai/providers`;
const clients = `${prefix}/api/filament/clients`;
const addresses = `${prefix}/api/filament/spoolman/addresses`;
const statusPath = `${prefix}${connectionPath}/status`;
const member = { profile: "ada", role: "member", version: 0, printer_ids: [] };
const admin = { profile: "grace", role: "admin", version: 0 };
const expired = "Filament can't tell who you are";
const denied = "You don't have access to Filament";
const unavailable = "Filament can't check your access right now";

afterEach(() => {
  delete document.documentElement.dataset["filamentHost"];
  delete document.documentElement.dataset["ingressPath"];
});

function Failure({ status, retry }: AccessFailure) {
  const notice = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (notice.current) showAccessFailure(notice.current, status, retry, true);
  }, [status, retry]);
  return (
    <Shell current={null} product="filament">
      <div ref={notice} />
    </Shell>
  );
}

function open(path = "/settings", person: unknown = member) {
  setReleaseFixture(["filament", "settings"]);
  document.documentElement.dataset["filamentHost"] = "home-assistant";
  document.documentElement.dataset["ingressPath"] = prefix;
  window.history.replaceState(null, "", prefix + path);
  const api = fakeApi({
    [permissions]: { body: person },
    [`GET ${providers}`]: { body: { providers: [], keeps_keys: true } },
    [`GET ${prefix}${choicesPath}`]: { body: none },
    [`GET ${clients}`]: { body: { clients: [] } },
    [`GET ${addresses}`]: { body: { addresses: [] } },
    [`GET ${statusPath}`]: { body: { state: "connected" } },
    [`GET ${prefix}${climatePath}`]: { body: { bindings: [] } },
    [`GET ${prefix}/api/filament/places`]: { body: { places: [] } },
  });
  render(
    <FilamentHost value={filamentHost()}>
      <WorkshopAccess requireProfile ingressFailure={Failure}>
        <Shell current="Settings" product="filament">
          <LitSettings />
        </Shell>
      </WorkshopAccess>
    </FilamentHost>,
  );
  return { api, user: userEvent.setup() };
}

function expectNoLocalServices(api: ReturnType<typeof fakeApi>) {
  expect(screen.queryByRole("button", { name: /Sign in|Sign out|Recovery|passkey/i })).toBeNull();
  expect(screen.queryByRole("link", { name: "Sign in" })).toBeNull();
  expect(screen.queryByRole("heading", { name: /People|Sign-in|Network|Tailscale|My devices/ })).toBeNull();
  expect(api.navigations()).toEqual([]);
  for (const path of [
    "/api/sign-in",
    "/api/sign-in-policy",
    "/api/identity-providers",
    "/api/people",
    "/api/filament/trusted-proxies",
    "/api/filament/tailscale",
    "/api/filament/tailscale/devices",
    connectionPath,
    powerPath,
    "/api/printers",
    "/api/projects/storage/settings",
  ]) {
    expect(api.sent("GET", path)).toEqual([]);
    expect(api.sent("GET", prefix + path)).toEqual([]);
  }
}

function categories() {
  return within(screen.getByRole("navigation", { name: "Settings categories" }));
}

test("an App Member follows a protected invoice bookmark back to personal providers", async () => {
  const { api, user } = open("/settings?category=filament");
  const connect = await screen.findByRole("link", { name: "Connect a provider" });
  expect(connect.getAttribute("href")).toBe(`${prefix}/settings#ai-providers`);
  expect(screen.getByText("Filament by Prism3D")).toBeTruthy();
  expect(screen.queryByRole("heading", { name: /API clients|Spoolman/ })).toBeNull();
  expect(api.sent("GET", clients)).toEqual([]);
  expect(api.sent("GET", addresses)).toEqual([]);
  connect.focus();
  await user.keyboard("{Enter}");
  expect(document.activeElement).toBe(screen.getByRole("region", { name: "AI providers" }));
  expect(screen.getByText(/Home Assistant manages sign-in. You are a Member here/)).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Appearance" })).toBeTruthy();
  expect(await screen.findByText("Connected")).toBeTruthy();
  const card = within(screen.getByRole("region", { name: "Home Assistant" }));
  expect(card.queryByRole("button")).toBeNull();
  expect(card.queryByLabelText(/token|url/i)).toBeNull();
  expect(api.sent("GET", prefix + devicesPath)).toEqual([]);
  expect(api.sent("GET", prefix + climatePath)).toEqual([]);
  expect(
    categories()
      .getAllByRole("link")
      .map((link) => link.getAttribute("href")),
  ).toEqual([`${prefix}/settings`, `${prefix}/settings?category=filament`]);
  expectNoLocalServices(api);
});

for (const person of [member, admin]) {
  test(`an App ${person.role} can choose a shared model, only Admins can manage it`, async () => {
    const { api, user } = open("/settings", person);
    api.route(`GET ${providers}`, { body: { providers: [ollama], keeps_keys: false } });
    api.route(`GET ${prefix}${modelsPath(ollama)}`, { body: { models: localModels } });
    api.route(`PUT ${prefix}${choicesPath}`, () => {
      const body = { preferred: on(ollama, "qwen3-vl"), backup: null };
      api.route(`GET ${prefix}${choicesPath}`, { body });
      return { body };
    });
    await user.click(await screen.findByRole("button", { name: /Shared local service/ }));
    for (const name of ["Edit connection", "Remove provider"]) {
      expect(!!screen.queryByRole("button", { name })).toBe(person.role === "admin");
    }
    await user.click(categories().getByRole("link", { name: "Filament" }));
    expect(window.location.pathname + window.location.search).toBe(`${prefix}/settings?category=filament`);
    await user.click(await screen.findByRole("button", { name: "Choose a model" }));
    await user.click(await screen.findByRole("button", { name: /^qwen3-vl/ }));
    await screen.findByRole("button", { name: /^Preferred model.*qwen3-vl/ });
  });
}

test("an App Admin manages integrations without local sign-in policy or a tailnet", async () => {
  const { api, user } = open("/settings", admin);
  await screen.findByText(/Home Assistant administrators are Filament Admins/);
  expect(screen.getByRole("region", { name: "AI providers" })).toBeTruthy();
  const note = within(screen.getByRole("region", { name: "Home Assistant" }));
  expect(await note.findByText("Connected")).toBeTruthy();
  expect(note.getByRole("button", { name: "Add sensor" })).toBeTruthy();
  expect(note.queryByRole("button", { name: /connection|Try now/ })).toBeNull();
  expect(note.queryByLabelText(/token|url/i)).toBeNull();
  expect(note.queryByRole("textbox")).toBeNull();
  expectNoLocalServices(api);
  await user.click(categories().getByRole("link", { name: "Filament" }));
  expect(screen.getByRole("heading", { name: "Invoice reading" })).toBeTruthy();
  await user.click(await screen.findByRole("button", { name: "Register a client" }));
  const client = { id: "scale", name: "Scale", scopes: ["spools:read"], created_at: "2026-01-01T00:00:00Z" };
  api.route(`POST ${clients}`, { status: 201, body: { ...client, secret: "example" } });
  api.route(`GET ${clients}`, { body: { clients: [client] } });
  await user.type(screen.getByRole("textbox", { name: "Name" }), "Scale");
  await user.click(screen.getByRole("checkbox", { name: "Spools: read" }));
  await user.click(screen.getByRole("button", { name: "Register" }));
  await screen.findByRole("button", { name: "Copy secret" });
  expect(screen.queryByRole("button", { name: "Copy token address" })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Done" }));
  const address = {
    id: "a",
    name: "Bench",
    network: "192.0.2.3",
    created_at: client.created_at,
    last_request_at: null,
  };
  api.route(`POST ${addresses}`, { status: 201, body: address });
  api.route(`GET ${addresses}`, { body: { addresses: [address] } });
  await user.click(screen.getByRole("button", { name: "Add an address" }));
  await user.type(screen.getByRole("textbox", { name: "Address" }), address.network);
  await user.type(screen.getByRole("textbox", { name: "What it is" }), address.name);
  await user.click(screen.getByRole("button", { name: "Add" }));
  await screen.findByRole("button", { name: "Remove Bench" });
  expect(screen.queryByRole("button", { name: "Copy spoolman server" })).toBeNull();
  expectNoLocalServices(api);
});

for (const [state, label] of [
  ["disconnected", "Disconnected · retrying"],
  ["not_connected", "Not connected"],
  ["checking", "Checking…"],
] as const) {
  test(`App shows ${label} without manual diagnostics or invalidating identity`, async () => {
    const { api } = open("/settings", admin);
    api.route(`GET ${statusPath}`, { body: { state, reason: "supervisor" } });
    const card = within(await screen.findByRole("region", { name: "Home Assistant" }));
    expect(await card.findByText(label)).toBeTruthy();
    if (state === "not_connected") expect(card.getByText(/Check the Filament App configuration/)).toBeTruthy();
    if (state === "disconnected") expect(card.getByText(/Your inventory keeps working/)).toBeTruthy();
    expect(card.queryByText(/supervisor|token|url/i)).toBeNull();
    expect(card.queryByRole("button")).toBeNull();
    expect(screen.getByRole("heading", { name: "Settings" })).toBeTruthy();
    expectNoLocalServices(api);
  });
}

test("a failed App status read retries without interrupting a verified Member", async () => {
  const { api } = open();
  api.route(`GET ${statusPath}`, { status: 503 });
  const card = within(await screen.findByRole("region", { name: "Home Assistant" }));
  await card.findByText("Disconnected · retrying");
  api.route(`GET ${statusPath}`, { body: { state: "connected" } });
  expect(await card.findByText("Connected", {}, { timeout: 12_000 })).toBeTruthy();
  expect(card.queryByRole("button")).toBeNull();
  expectNoLocalServices(api);
}, 13_000);

test("an App Member can ask for help without being offered connection or sensor setup", async () => {
  const { api } = open();
  api.route(`GET ${statusPath}`, { body: { state: "not_connected" } });
  const card = within(await screen.findByRole("region", { name: "Home Assistant" }));
  expect(await card.findByText(/Ask a Home Assistant administrator/)).toBeTruthy();
  expect(card.queryByRole("button")).toBeNull();
});

for (const [status, heading] of [
  [401, expired],
  [403, denied],
  [503, unavailable],
] as const) {
  test(`a ${status} on recheck discards App drafts and recovers only after verification`, async () => {
    const { api, user } = open("/settings#ai-providers");
    await user.click(await screen.findByRole("button", { name: "Add a provider" }));
    await user.click(screen.getByRole("button", { name: /^Anthropic/ }));
    const field = screen.getByLabelText("API key");
    await user.type(field, "unfinished");
    api.route(permissions, { status });
    fireEvent(window, new Event("focus"));
    await screen.findByRole("heading", { name: heading });
    expect(field.isConnected).toBe(false);
    expect(screen.queryByRole("navigation")).toBeNull();
    expect(screen.queryByRole("button", { name: "Menu" })).toBeNull();
    expectNoLocalServices(api);
    api.route(permissions, { body: member });
    if (status === 403) {
      expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
      fireEvent(window, new Event("pageshow"));
    } else {
      await user.click(screen.getByRole("button", { name: "Try again" }));
    }
    await screen.findByRole("button", { name: "Add a provider" });
    expect(screen.queryByLabelText("API key")).toBeNull();
    expect(window.location.pathname + window.location.hash).toBe(`${prefix}/settings#ai-providers`);
  });
}

test("the App never offers setup or Guest inventory, even at /login", async () => {
  const { api } = open("/login", { role: "guest" });
  await screen.findByRole("heading", { name: expired });
  expect(screen.queryByRole("navigation")).toBeNull();
  expectNoLocalServices(api);
});

test("an unverifiable App profile does not open inventory or start its change stream", async () => {
  const { api } = open("/filament/spools", { role: "admin" });
  const events = api.stream(`${prefix}/api/filament/events`);
  await screen.findByRole("heading", { name: unavailable });
  expect(screen.queryByRole("navigation")).toBeNull();
  expect(events.opened()).toBe(0);
  expect(api.sent("GET", `${prefix}/api/filament/spools`)).toEqual([]);
  expectNoLocalServices(api);
});

test("a denied personal write overrides an in-flight permissions recheck", async () => {
  const { api, user } = open();
  await user.click(await screen.findByRole("button", { name: "Add a provider" }));
  await user.click(screen.getByRole("button", { name: /^Anthropic/ }));
  await user.type(screen.getByLabelText("API key"), "example");
  let finish = () => {};
  api.route(
    permissions,
    () =>
      new Promise((resolve) => {
        finish = () => resolve({ body: member });
      }),
  );
  fireEvent(window, new Event("focus"));
  api.route(`POST ${providers}`, { status: 401 });
  await user.click(screen.getByRole("button", { name: "Connect" }));
  await screen.findByRole("heading", { name: expired });
  expect(nth(api.sent("POST", providers), 0).headers.get("X-Filament-If-Profile")).toBe(member.profile);
  await act(async () => finish());
  expect(screen.getByRole("heading", { name: expired })).toBeTruthy();
  expect(screen.queryByLabelText("API key")).toBeNull();
  expectNoLocalServices(api);
});

test("a changed role cannot inherit Admin controls", async () => {
  const { api } = open("/settings?category=filament", admin);
  const register = await screen.findByRole("button", { name: "Register a client" });
  api.route(permissions, { body: { ...member, profile: admin.profile } });
  fireEvent(window, new Event("pageshow"));
  await waitFor(() => expect(register.isConnected).toBe(false));
  expectNoLocalServices(api);
});

for (const [path, status, heading] of [
  [providers, 401, expired],
  [clients, 403, denied],
  [addresses, 503, unavailable],
] as const) {
  test(`an ingress denial at ${path} replaces all private content`, async () => {
    const { api } = open("/settings?category=filament", admin);
    api.route(`GET ${path}`, { status, headers: status === 401 ? {} : { "X-Filament-Access": "denied" } });
    await screen.findByRole("heading", { name: heading });
    expect(screen.queryByRole("heading", { name: "Settings" })).toBeNull();
    expectNoLocalServices(api);
  });
}

test("a client-specific refusal is not an invitation to turn on local sign-in", async () => {
  const { api } = open("/settings?category=filament", admin);
  api.route(`GET ${clients}`, { status: 403 });
  await screen.findByText(/API clients could not be read/);
  expect(screen.queryByText(/Require sign-in/)).toBeNull();
  expect(screen.getByRole("button", { name: "Add an address" })).toBeTruthy();
  expectNoLocalServices(api);
});
