import { afterEach, describe, expect, test } from "bun:test";
import { fireEvent, render, screen, waitFor, waitForElementToBeRemoved, within } from "@testing-library/react";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { noName, noScope, signInFirst, unread } from "../clients";
import { ApiClients } from "../section";

const path = "/api/filament/clients";
const scale = {
  id: "3f0f7d2e-8a51-4a2e-9a8c-5c7d0b1e2f34",
  name: "Kitchen scale",
  scopes: ["condition:write"],
  created_at: "2026-12-14T12:00:00Z",
  last_token_at: null,
  last_request_at: null,
  last_address: null,
};
const assistant = {
  id: "c2",
  name: "Home Assistant",
  scopes: ["spools:read", "condition:read", "condition:write"],
  created_at: "2026-12-12T12:00:00Z",
  last_token_at: "2026-12-17T09:41:00Z",
  last_request_at: null,
  last_address: null,
};
const printer = {
  id: "c3",
  name: "Print farm",
  scopes: ["spools:read"],
  created_at: "2026-12-12T12:00:00Z",
  last_token_at: "2026-12-17T09:41:00Z",
  last_request_at: "2026-12-18T09:41:00Z",
  last_address: "100.70.12.9",
};
const unplaced = { ...printer, id: "c4", name: "Shelf scanner", last_address: null };

function workshop(clients: unknown[] = [assistant]) {
  return fakeApi({ [`GET ${path}`]: { body: { clients, scopes: [] } } });
}

const realClipboard = navigator.clipboard;
afterEach(() => {
  Object.defineProperty(navigator, "clipboard", { value: realClipboard, configurable: true });
});

async function openForm() {
  fireEvent.click(await screen.findByRole("button", { name: "Register a client" }));
}

describe("the API clients section, listing", () => {
  test("lists each client with what it may do and when it last got a token", async () => {
    workshop([assistant, scale]);
    render(<ApiClients />);
    expect(await screen.findByText("Spools: read · Condition: read and write")).toBeTruthy();
    expect(screen.getByText("Condition: write")).toBeTruthy();
    expect(screen.getByText(/^Registered .* · last token /)).toBeTruthy();
    expect(screen.getByText(/^Registered .* · no token yet$/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Revoke Kitchen scale" })).toBeTruthy();
  });

  test("shows when and from where a client last called the API, once it has", async () => {
    workshop([printer, unplaced]);
    render(<ApiClients />);
    expect(await screen.findByText(/^Registered .* · last request .*, from 100\.70\.12\.9$/)).toBeTruthy();
    expect(screen.getByText(/^Registered .* · last request (?:(?!from).)*$/)).toBeTruthy();
  });

  test("while sign-in is off, says why there are no clients and offers no form", async () => {
    fakeApi({ [`GET ${path}`]: { status: 403 } });
    render(<ApiClients />);
    expect(await screen.findByText(signInFirst)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Register a client" })).toBeNull();
  });

  test("says when the clients cannot be read", async () => {
    fakeApi({ [`GET ${path}`]: { status: 502 } });
    render(<ApiClients />);
    expect((await screen.findByRole("alert")).textContent).toBe(unread);
  });

  test("sends someone signed out to sign in", async () => {
    const api = fakeApi({ [`GET ${path}`]: { status: 401 } });
    render(<ApiClients />);
    await waitFor(() => expect(api.navigations()).toEqual(["/login?next=%2Fsettings"]));
  });
});

describe("the API clients section, registering", () => {
  test("asks for a name and at least one scope before registering", async () => {
    const api = workshop();
    render(<ApiClients />);
    await openForm();
    fireEvent.click(screen.getByRole("button", { name: "Register" }));
    expect((await screen.findByRole("alert")).textContent).toBe(noName);
    fireEvent.change(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Kitchen scale" } });
    fireEvent.click(screen.getByRole("button", { name: "Register" }));
    expect((await screen.findByRole("alert")).textContent).toBe(noScope);
    expect(api.sent("POST", path)).toHaveLength(0);
    expect(screen.queryByRole("checkbox", { name: "Catalog: write" })).toBeNull();
    expect(screen.getByRole("checkbox", { name: "Catalog: read" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("textbox", { name: "Name" })).toBeNull();
  });

  test("registers a client, shows its id, secret and token address once, and lists it", async () => {
    const api = workshop();
    api.route(`POST ${path}`, () => {
      api.route(`GET ${path}`, { body: { clients: [assistant, scale], scopes: [] } });
      return { status: 201, body: { ...scale, secret: "example-secret" } };
    });
    render(<ApiClients />);
    await openForm();
    fireEvent.change(screen.getByRole("textbox", { name: "Name" }), { target: { value: "  Kitchen scale " } });
    fireEvent.click(screen.getByRole("checkbox", { name: "Condition: write" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "Spools: read" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "Spools: read" }));
    fireEvent.click(screen.getByRole("button", { name: "Register" }));
    const shown = await screen.findByRole("status");
    expect(nth(api.sent("POST", path), 0).body).toEqual({ name: "Kitchen scale", scopes: ["condition:write"] });
    expect(within(shown).getByText("example-secret")).toBeTruthy();
    expect(within(shown).getByText(scale.id)).toBeTruthy();
    expect(within(shown).getByText(`${window.location.origin}/api/filament/v1/token`)).toBeTruthy();
    expect(await screen.findByRole("button", { name: "Revoke Kitchen scale" })).toBeTruthy();
    expect(screen.queryByRole("textbox", { name: "Name" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(screen.queryByText("example-secret")).toBeNull();
    expect(screen.getByRole("button", { name: "Register a client" })).toBeTruthy();
  });
});

describe("the API clients section, the secret shown once", () => {
  test("copies each value, and says so when the browser will not", async () => {
    const copied: string[] = [];
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: async (text: string) => void copied.push(text) },
      configurable: true,
    });
    const api = workshop([scale]);
    api.route(`POST ${path}`, { status: 201, body: { ...scale, secret: "example-secret" } });
    render(<ApiClients />);
    await openForm();
    fireEvent.change(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Kitchen scale" } });
    fireEvent.click(screen.getByRole("checkbox", { name: "Condition: write" }));
    fireEvent.click(screen.getByRole("button", { name: "Register" }));
    fireEvent.click(await screen.findByRole("button", { name: "Copy secret" }));
    expect(await screen.findByText("Secret copied.")).toBeTruthy();
    expect(copied).toEqual(["example-secret"]);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: async () => Promise.reject(new Error("denied")) },
      configurable: true,
    });
    fireEvent.click(screen.getByRole("button", { name: "Copy client id" }));
    expect(await screen.findByText("Could not copy the client id. Select it and copy it instead.")).toBeTruthy();
  });

  test("a secret on screen goes when its client is no longer listed", async () => {
    const api = workshop();
    api.route(`POST ${path}`, { status: 201, body: { ...scale, secret: "example-secret" } });
    render(<ApiClients />);
    await openForm();
    fireEvent.change(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Kitchen scale" } });
    fireEvent.click(screen.getByRole("checkbox", { name: "Condition: write" }));
    fireEvent.click(screen.getByRole("button", { name: "Register" }));
    expect(await screen.findByRole("button", { name: "Register a client" })).toBeTruthy();
    expect(screen.queryByText("example-secret")).toBeNull();
  });

  test("shows the server's reason when it refuses a client, and keeps the form", async () => {
    const api = workshop();
    api.route(`POST ${path}`, { status: 409, body: { error: "A client already has that name." } });
    render(<ApiClients />);
    await openForm();
    fireEvent.change(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Home Assistant" } });
    fireEvent.click(screen.getByRole("checkbox", { name: "Labels: read" }));
    fireEvent.click(screen.getByRole("button", { name: "Register" }));
    expect((await screen.findByRole("alert")).textContent).toBe("A client already has that name.");
    expect(screen.getByRole("textbox", { name: "Name" })).toBeTruthy();
  });
  test("a copy note does not carry over to the next client's secret", async () => {
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async () => {} }, configurable: true });
    const api = workshop([scale, assistant]);
    api.route(`POST ${path}`, { status: 201, body: { ...scale, secret: "example-secret" } });
    render(<ApiClients />);
    await openForm();
    fireEvent.change(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Kitchen scale" } });
    fireEvent.click(screen.getByRole("checkbox", { name: "Condition: write" }));
    fireEvent.click(screen.getByRole("button", { name: "Register" }));
    fireEvent.click(await screen.findByRole("button", { name: "Copy secret" }));
    expect(await screen.findByText("Secret copied.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Done" }));

    api.route(`POST ${path}`, { status: 201, body: { ...assistant, secret: "another-secret" } });
    await openForm();
    fireEvent.change(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Home Assistant" } });
    fireEvent.click(screen.getByRole("checkbox", { name: "Spools: read" }));
    fireEvent.click(screen.getByRole("button", { name: "Register" }));
    expect(await screen.findByText("another-secret")).toBeTruthy();
    expect(screen.queryByText("Secret copied.")).toBeNull();
  });
});

describe("the API clients section, revoking", () => {
  test("closes the dialog and says why when sign-in went off before the revoke", async () => {
    const api = workshop([scale]);
    api.route(`DELETE ${path}/${scale.id}`, { status: 403 });
    render(<ApiClients />);
    fireEvent.click(await screen.findByRole("button", { name: "Revoke Kitchen scale" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Revoke" }));
    expect(await screen.findByText(signInFirst)).toBeTruthy();
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(screen.queryByRole("button", { name: "Register a client" })).toBeNull();
  });

  test("revokes a client after asking", async () => {
    const api = workshop([assistant, scale]);
    api.route(`DELETE ${path}/${scale.id}`, () => {
      api.route(`GET ${path}`, { body: { clients: [assistant], scopes: [] } });
      return { status: 204 };
    });
    render(<ApiClients />);
    fireEvent.click(await screen.findByRole("button", { name: "Revoke Kitchen scale" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Revoke Kitchen scale?" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Revoke" }));
    await waitForElementToBeRemoved(() => screen.queryByRole("button", { name: "Revoke Kitchen scale" }));
    expect(api.sent("DELETE", `${path}/${scale.id}`)).toHaveLength(1);
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  test("keeps the dialog open with a notice when a revoke fails, and cancelling clears it", async () => {
    const api = workshop([scale]);
    api.route(`DELETE ${path}/${scale.id}`, { status: 500 });
    render(<ApiClients />);
    fireEvent.click(await screen.findByRole("button", { name: "Revoke Kitchen scale" }));
    const dialog = await screen.findByRole("alertdialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Revoke" }));
    expect(await within(dialog).findByText("Nothing was changed. Try again.")).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});
