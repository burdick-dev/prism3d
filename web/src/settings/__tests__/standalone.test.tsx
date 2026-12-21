import { expect, test } from "bun:test";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { WorkshopAccess } from "../../access";
import { StandaloneFilament } from "../../filament/host";
import { Settings } from "../settings";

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

function open({ path = "/settings", required = true, person = admin } = {}) {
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
    [`GET ${clients}`]: { body: { clients: [] } },
    [`GET ${addresses}`]: { body: { addresses: [] } },
  });
  window.history.replaceState(null, "", path);
  render(
    <StandaloneFilament value={true}>
      <WorkshopAccess requireProfile>
        <Settings />
      </WorkshopAccess>
    </StandaloneFilament>,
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
    "/api/settings/home-assistant",
    "/api/ai/providers",
    "/api/ai/models/invoice",
    "/api/projects/discover/settings",
    "/api/projects/storage/settings",
    "/api/projects/community-accounts/myminifactory",
    "/api/projects/revision-policies",
  ]) {
    expect(api.sent("GET", path)).toEqual([]);
  }
  const unavailable = /printer|camera|fleet|library|connected accounts|home assistant|invoice/i;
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
  expect(api.sent("PUT", "/api/people/grace/access")[0].body).toEqual({ role: "member", version: 3, printer_ids: [] });
  expectNoWorkshopServices(api);
});

test("standalone Member's Filament bookmark opens personal settings without Admin or workshop requests", async () => {
  const { api } = open({ person: member, path: filament });
  await screen.findByRole("button", { name: "Recovery code" });
  expect(screen.getByRole("heading", { name: "My devices" })).toBeTruthy();
  expect(screen.getByText("Your profile")).toBeTruthy();
  expect(screen.getByText(/Passkeys and recovery codes for your own profile/)).toBeTruthy();
  expect(screen.getByText(/set up by a Filament Admin/)).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Appearance" })).toBeTruthy();
  expect(categoryNames()).toEqual(["General"]);
  expect(screen.queryAllByText(/Ada|Change access|Create invite code|^Member$/)).toHaveLength(0);
  for (const path of [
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

test("standalone Admin opens Filament directly and keeps a client draft across keyboard navigation", async () => {
  const { api, user } = open({ path: filament });
  await user.click(await screen.findByRole("button", { name: "Register a client" }));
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
