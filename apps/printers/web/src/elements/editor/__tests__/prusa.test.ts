import { expect, test } from "bun:test";
import { waitFor } from "@testing-library/dom";
import type { PrusaPrinter } from "../../../fleet-data/prusa-fleet";
import {
  click,
  closed,
  deferred,
  enter,
  error,
  local,
  member,
  mount,
  prusa,
  status,
  submit,
  type View,
} from "./fixture";

const accounts = "GET /api/connected-accounts/prusa";
const discover = "POST /api/connected-accounts/prusa/printers";
const check = "POST /api/connected-accounts/prusa/test-printers";
const enroll = "POST /api/connected-accounts/prusa/enroll";
const connect = "POST /api/connected-accounts/prusa/connect";
const personal = "GET /api/printers/prusa-connect";
const share = "POST /api/printers/prusa-connect/add-local";
const garage = {
  id: "67156da3-620e-499c-889b-8359d95ddd16",
  revision: "1896056c-abd2-4660-9835-8a297c78f4b4",
  name: "Garage Prusa",
  status: "connected",
  checked_at: "2025-01-01T12:00:00Z",
  prusa_connect_verified: true,
  printables_verified: false,
};
const cloud = { id: "a", organization_id: null, name: "Blue", model: "XL", online: true, state: "Idle" };
const result = { id: "a", organization_id: null, status: "passed", proof: "fixture-proof" };
const localMatch = { ...result, local_id: local.id, local_name: local.name };
const snapshot: PrusaPrinter = {
  id: "d514509a-dcce-4e93-8162-338d1b83588f",
  account_id: garage.id,
  revision: garage.revision,
  name: "Private XL",
  location: "Private room",
  model: "XL",
  connection: garage.name,
  state: "Idle",
  online: true,
  checked_at: garage.checked_at,
  can_add_local: true,
};

const links = (...connections: object[]) => Response.json({ enabled: true, connections });
const found = (...printers: object[]) => Response.json({ printers, truncated: false });
const checks = (...results: object[]) => Response.json({ results });
const callback = `?prusa=connected&prusa_id=${garage.id}`;
const fleetId = (item: PrusaPrinter) => `prusa:${item.account_id}:${item.id}:${item.revision}:`;

function returning(search = callback, routes = {}) {
  return mount({
    mode: "prusa-return",
    session: member,
    search,
    routes: {
      [accounts]: () => links(garage),
      [discover]: () => found(cloud),
      [check]: () => checks(localMatch),
      ...routes,
    },
  });
}

test("a Member return is read once, then review and explicit confirmation link only the tested printer", async () => {
  const view = returning(callback, { [enroll]: () => status(204) });
  const blue = await view.screen.findByRole("checkbox", { name: /Blue/ });
  expect(blue).toHaveProperty("checked", false);
  expect(view.win.location.search).toBe("");
  await click(view, /Blue/, "checkbox");
  await click(view, "Test selected");
  await click(view, "Continue with 1 printer");
  expect(view.screen.getByLabelText("Printer name")).toHaveProperty("value", "Blue");
  await submit(view, "Review");
  expect(view.sent(enroll)).toEqual([]);
  await click(view, `Link to ${local.name}`);
  await click(view, "Done", "link");
  await closed(view);
  expect(view.sent(enroll)).toEqual([
    {
      id: garage.id,
      revision: garage.revision,
      printers: [
        { id: "a", organization_id: null, proof: "fixture-proof", name: "Blue", location: null, local_id: local.id },
      ],
    },
  ]);
});

test("a targeted link filters standalone and wrong local IDs even with the same display name", async () => {
  const view = mount({
    mode: "link",
    printer: local.id,
    routes: {
      "GET /api/printers/": () => foundLocal(),
      [accounts]: () => links(garage),
      [discover]: () =>
        found(
          { ...cloud, local_id: local.id },
          { ...cloud, id: "b", name: "Red" },
          { ...cloud, id: "c", name: "Saved", already_added: true },
        ),
      [check]: () => checks(result, { ...localMatch, id: "b", local_id: "44d2a969-31aa-4ff5-91d5-4b546fb14067" }),
    },
  });
  expect(await view.screen.findByRole("heading", { name: `Link Prusa Connect to ${local.name}` })).toBeInstanceOf(
    HTMLElement,
  );
  await click(view, /Garage Prusa/);
  await click(view, "Select all available");
  expect(view.screen.queryByRole("checkbox", { name: /Saved/ })).toBeNull();
  await click(view, "Test selected");
  await view.screen.findByRole("button", { name: "Back" });
  expect(view.screen.queryByRole("button", { name: /Continue with/ })).toBeNull();
  view.route(check, () => checks(result, { ...localMatch, id: "b", local_name: "Different display name" }));
  await click(view, "Back");
  await click(view, "Test selected");
  await click(view, "Continue with 1 printer");
  expect(view.screen.getByLabelText("Printer name")).toHaveProperty("value", "Red");
  await submit(view, "Review");
  view.route(enroll, () => status(204));
  await click(view, "Link to Different display name");
  await view.screen.findByRole("link", { name: "Done" });
  expect(view.sent(enroll)).toEqual([
    expect.objectContaining({
      printers: [
        { id: "b", organization_id: null, proof: "fixture-proof", name: "Red", location: null, local_id: local.id },
      ],
    }),
  ]);
});

function foundLocal() {
  return Response.json([{ ...local, model: prusa }]);
}

test("an ambiguous return is scrubbed without choosing an account", async () => {
  const view = returning(`${callback}&prusa_id=another`);
  expect(await view.screen.findByRole("button", { name: /Garage Prusa/ })).toBeInstanceOf(HTMLButtonElement);
  expect(view.win.location.search).toBe("");
  expect(view.sent(discover)).toEqual([]);
});

test("cancelled sign-in keeps account choices; empty and failed discovery can recover", async () => {
  const view = returning("?prusa=cancelled", { [discover]: () => status(502) });
  await error(view, "cancelled");
  await click(view, /Garage Prusa/);
  await error(view, "unreachable");
  view.route(discover, () => found());
  await click(view, "Retry printer check");
  await waitFor(() => expect(view.screen.getByRole("status").dataset["state"]).toBe("empty"));
  view.route(discover, () => found(cloud));
  await click(view, "Retry printer check");
  expect(await view.screen.findByRole("checkbox", { name: /Blue/ })).toHaveProperty("checked", false);
});

test("a failed account load retries and an unavailable service never asks for credentials", async () => {
  const view = returning("", { [accounts]: () => status(503) });
  await error(view, "load_failed");
  view.route(accounts, () => status(404));
  await click(view, "Retry");
  expect(await view.screen.findByRole("button", { name: "Cancel" })).toBeInstanceOf(HTMLButtonElement);
  expect(view.screen.queryByRole("textbox", { name: "Connection name" })).toBeNull();
});

test("returning focus clears old private discovery and verifies the current session without replaying return", async () => {
  const view = returning();
  await view.screen.findByRole("checkbox", { name: /Blue/ });
  view.route(accounts, () => status(401));
  view.win.dispatchEvent(new Event("focus"));
  expect(await view.screen.findByRole("link", { name: "Sign in to Prism3D" })).toBeInstanceOf(HTMLAnchorElement);
  expect(view.screen.queryByRole("checkbox", { name: /Blue/ })).toBeNull();
  expect(view.sent(discover)).toEqual([{ id: garage.id, revision: garage.revision }]);
});

test("an expired account requires reconnect and invalid provider URLs are never opened", async () => {
  const view = returning("", {
    [accounts]: () => links({ ...garage, status: "expired" }),
    [connect]: () => Response.json({ authorization_url: "https://provider.invalid/authorize?state=fixture" }),
  });
  await click(view, /Garage Prusa.*Reconnect/);
  expect(view.sent(discover)).toEqual([]);
  expect(view.screen.getByLabelText("Connection name")).toHaveProperty("value", garage.name);
  await submit(view, "Sign in on Prusa’s site");
  await error(view, "unreachable");
  expect(view.sent(connect)).toEqual([
    { id: garage.id, revision: garage.revision, name: garage.name, return_to: "printers" },
  ]);
  expect(view.win.location.pathname).toBe("/");
  await click(view, "Cancel");
  expect(view.screen.getByRole("button", { name: /Garage Prusa.*Reconnect/ })).toBeInstanceOf(HTMLButtonElement);
});

function sharing(printer = snapshot, routes = {}) {
  return mount({ mode: "link", printer: fleetId(printer), routes: { [personal]: () => found(printer), ...routes } });
}

async function reviewSharing(view: View) {
  await view.screen.findByRole("dialog", { name: "Add PrusaLink" });
  await view.screen.findByRole("combobox", { name: "Model" });
  enter(view, "Address", "prusa.invalid");
  enter(view, "PrusaLink API key", "made-up-fixture-key");
  enter(view, "Shared name", "Shared XL");
  await submit(view, "Review sharing");
}

test("only the model prefills; sharing needs consent and never exposes private details or the key", async () => {
  const view = sharing(snapshot, { [share]: () => Response.json({ id: local.id }, { status: 200 }) });
  await view.screen.findByRole("dialog", { name: "Add PrusaLink" });
  await waitFor(() => expect(view.screen.getByRole("combobox", { name: "Model" })).toHaveProperty("value", prusa.id));
  expect(view.screen.getByLabelText("Shared name")).toHaveProperty("value", "");
  expect(view.screen.getByLabelText("Shared location (optional)")).toHaveProperty("value", "");
  await reviewSharing(view);
  const preview = await view.screen.findByRole("dialog", { name: "Share with the workshop?" });
  expect(preview.textContent?.includes("Private XL")).toBe(false);
  expect(preview.textContent?.includes("Private room")).toBe(false);
  expect(preview.textContent?.includes("Garage Prusa")).toBe(false);
  expect(preview.textContent?.includes("made-up-fixture-key")).toBe(false);
  expect(view.screen.getByRole("button", { name: "Connect and share" })).toHaveProperty("disabled", true);
  await click(view, "Share this printer with the workshop", "checkbox");
  await click(view, "Connect and share");
  await closed(view);
  expect(view.sent(share)).toEqual([
    {
      id: snapshot.id,
      account_id: snapshot.account_id,
      revision: snapshot.revision,
      name: "Shared XL",
      location: null,
      address: "prusa.invalid",
      token: "made-up-fixture-key",
      model: prusa.id,
      share_with_workshop: true,
    },
  ]);
});

test("unknown Connect model never guesses from its private display name", async () => {
  const view = sharing({ ...snapshot, name: "Prusa XL", model: "unknown" });
  const model = await view.screen.findByRole("combobox", { name: "Model" });
  expect(model).toHaveProperty("value", "");
  expect(model).toHaveProperty("required", true);
});

test("a failed or malformed sharing reply withdraws consent and explicit confirmation can recover", async () => {
  const view = sharing(snapshot, { [share]: () => Response.json({ id: 123 }, { status: 201 }) });
  await reviewSharing(view);
  await click(view, "Share this printer with the workshop", "checkbox");
  await click(view, "Connect and share");
  await error(view, "lost");
  expect(view.closed).toEqual([]);
  expect(view.screen.getByRole("button", { name: "Connect and share" })).toHaveProperty("disabled", true);
  view.route(share, () => Response.json({ code: "prusa_identity_mismatch" }, { status: 409 }));
  await click(view, "Share this printer with the workshop", "checkbox");
  await click(view, "Connect and share");
  await error(view, "prusa_identity_mismatch");
  view.route(share, () => Response.json({ id: local.id }, { status: 201 }));
  await click(view, "Share this printer with the workshop", "checkbox");
  await click(view, "Connect and share");
  await closed(view);
});

test("a different binding discards draft credentials and a late success cannot close the new dialog", async () => {
  const pending = deferred<Response>();
  const next = { ...snapshot, revision: "a-different-binding" };
  const view = sharing(snapshot, { [personal]: () => found(snapshot, next), [share]: () => pending.promise });
  await reviewSharing(view);
  await click(view, "Share this printer with the workshop", "checkbox");
  await click(view, "Connect and share");
  view.control.setAttribute("printer-id", fleetId(next));
  await view.screen.findByRole("dialog", { name: "Add PrusaLink" });
  pending.resolve(Response.json({ id: local.id }, { status: 201 }));
  await view.control.updateComplete;
  expect(view.closed).toEqual([]);
  expect(view.screen.getByLabelText("PrusaLink API key")).toHaveProperty("value", "");
  expect(view.screen.getByLabelText("Shared name")).toHaveProperty("value", "");
});
