import { expect, spyOn, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { status } from "../../../settings/__tests__/fixture";
import { accounts, click, connection, discovery, mount, path, returned, saved, submit, target } from "./fixture";

test("an accounts load failure offers retry instead of exposing a partial answer", async () => {
  const pending = Promise.withResolvers<Response>();
  const view = mount({ [`GET ${path}`]: () => pending.promise });
  expect(await view.screen.findByRole("status")).toBeTruthy();
  pending.resolve(Response.json({ enabled: true, connections: [connection, connection] }));
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  expect(view.screen.queryByRole("group", { name: connection.name })).toBeNull();
  view.route(`GET ${path}`, saved);
  await click(view, "Retry");
  expect(await view.screen.findByRole("group", { name: connection.name })).toBeTruthy();
  expect(view.screen.queryByRole("alert")).toBeNull();
});

test("an unauthorized return never opens a saved connection or starts discovery", async () => {
  const view = mount({ [`GET ${path}`]: () => status(401) }, { returnUrl: returned(connection.id) });
  expect(await view.screen.findByRole("button", { name: "Sign in to Prism3D" })).toBeTruthy();
  expect(view.screen.queryByRole("dialog")).toBeNull();
  expect(view.sent(`POST ${path}/printers`)).toEqual([]);
});

test("sign-in offers shell navigation only outside ingress", async () => {
  const view = mount({ [`GET ${path}`]: () => status(401) });
  const location = view.document.defaultView?.location;
  if (!location) throw new Error("Fixture has no navigation target");
  using assign = spyOn(location, "assign").mockImplementation(() => {});
  await click(view, "Sign in to Prism3D");
  expect(assign).toHaveBeenCalledWith("/login?next=%2Fsettings%3Fcategory%3Dgeneral%23connected-accounts");

  const ingress = mount({ [`GET ${path}`]: () => status(401) }, { ingressPath: "/ingress" });
  expect(await ingress.screen.findByRole("group", { name: "Prusa Connect" })).toBeTruthy();
  expect(ingress.screen.queryByRole("button", { name: "Sign in to Prism3D" })).toBeNull();
});

test("an unverified return cannot open a connection, even if a saved account has that ID", async () => {
  const view = mount(
    { [`GET ${path}`]: () => accounts([{ ...connection, status: "expired" }]) },
    { returnUrl: returned(connection.id) },
  );
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect(view.screen.queryByRole("dialog")).toBeNull();
});

test.each(["cancelled", "failed", "rejected", "limited", "stale", "duplicate"])(
  "a captured %s is reported without admitting or checking a connection",
  async (outcome) => {
    const url = returned(connection.id);
    url.searchParams.set("prusa", outcome);
    const view = mount({ [`GET ${path}`]: saved }, { returnUrl: url });
    expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe(outcome);
    expect(view.screen.queryByRole("dialog")).toBeNull();
    expect(view.sent(`POST ${path}/printers`)).toEqual([]);
  },
);

test.each([
  { http: 403, providerCode: undefined, expected: "address" },
  { http: 422, providerCode: undefined, expected: "name" },
  { http: 429, providerCode: undefined, expected: "limited" },
  { http: 503, providerCode: undefined, expected: "setup" },
  { http: 403, providerCode: "prusa_reconnect", expected: "reconnect" },
  { http: 403, providerCode: "prusa_rejected", expected: "rejected" },
])("connection errors surface the $expected state and keep the form open", async ({ http, providerCode, expected }) => {
  const view = mount({
    [`GET ${path}`]: saved,
    [`POST ${path}/connect`]: () =>
      Response.json({ code: providerCode, error: "private provider detail" }, { status: http }),
  });
  await click(view, "Manage");
  await click(view, "Use a different account");
  await submit(view, "Connect on Prusa’s site");
  const alert = await view.screen.findByRole("alert");
  expect(alert.getAttribute("data-error")).toBe(expected);
  expect(alert.textContent).not.toContain("private provider detail"); // allow-text-assert: private provider detail is absent
  expect(view.screen.getByRole("dialog", { name: "Prusa account" })).toBeTruthy();
});

test.each(["expired", "unavailable"] as const)(
  "%s connections can reconnect but cannot check printers",
  async (state) => {
    const view = mount({ [`GET ${path}`]: () => accounts([{ ...connection, status: state }]) });
    await click(view, "Manage");
    expect(await view.screen.findByRole("button", { name: "Reconnect" })).toBeTruthy();
    expect(view.screen.queryByRole("button", { name: "Test connection" })).toBeNull();
    expect(view.screen.queryByRole("button", { name: "Check for new printers" })).toBeNull();
    await click(view, "Reconnect");
    expect(await view.screen.findByRole("dialog", { name: "Prusa account" })).toBeTruthy();
    await click(view, "Cancel");
    expect(await view.screen.findByRole("dialog", { name: connection.name })).toBeTruthy();
  },
);

test("a server without Prusa still renders settings but offers no connect action", async () => {
  const view = mount({});
  expect(await view.screen.findByRole("group", { name: "Prusa Connect" })).toBeTruthy();
  expect(view.screen.queryByRole("button", { name: "Connect" })).toBeNull();
});

test("a disabled provider still allows removal of an existing connection", async () => {
  const view = mount({ [`GET ${path}`]: () => accounts([connection], false) });
  await click(view, "Manage");
  expect(await view.screen.findByRole("button", { name: "Remove connection" })).toBeTruthy();
  expect(view.screen.queryByRole("button", { name: "Test connection" })).toBeNull();
  expect(view.screen.queryByRole("button", { name: "Connect" })).toBeNull();
});

test("connection check confirms success only after refreshing the saved account", async () => {
  const readback = Promise.withResolvers<Response>();
  const view = mount({ [`GET ${path}`]: saved, [`POST ${path}/test`]: () => status(204) });
  await click(view, "Manage");
  view.route(`GET ${path}`, () => readback.promise);
  await click(view, "Test connection");
  const testing = await view.screen.findByRole<HTMLButtonElement>("button", { name: "Testing…" });
  expect(testing.disabled).toBe(true);
  expect(view.screen.queryByRole("status")).toBeNull();
  readback.resolve(saved());
  expect(await view.screen.findByRole("status")).toBeTruthy();
  expect(view.sent(`POST ${path}/test`)).toEqual([target]);
});

test.each([401, 503])("a %i readback hides previously saved details", async (code) => {
  const view = mount({
    [`GET ${path}`]: saved,
    [`POST ${path}/printers`]: () => discovery([]),
  });
  await click(view, "Manage");
  view.route(`GET ${path}`, () => status(code));
  await click(view, "Check for new printers");
  expect(await view.screen.findByRole("button", { name: code === 401 ? "Sign in to Prism3D" : "Retry" })).toBeTruthy();
  expect(view.screen.queryByRole("group", { name: connection.name })).toBeNull();
  expect(view.screen.queryByRole("dialog")).toBeNull();
});

test("removal asks for confirmation and preserves the other account", async () => {
  const other = { ...connection, id: connection.revision, name: "Workshop Prusa" };
  const view = mount({
    [`GET ${path}`]: () => accounts([connection, other]),
    [`POST ${path}/disconnect`]: () => status(204),
  });
  const row = await view.screen.findByRole("group", { name: connection.name });
  fireEvent.click(within(row).getByRole("button", { name: "Manage" }));
  await click(view, "Remove connection");
  await click(view, "Cancel");
  expect(view.sent(`POST ${path}/disconnect`)).toEqual([]);
  await click(view, "Remove connection");
  view.route(`GET ${path}`, () => accounts([other]));
  await click(view, "Remove");
  expect(await view.screen.findByRole("status")).toBeTruthy();
  expect(view.screen.queryByRole("dialog")).toBeNull();
  expect(view.screen.queryByRole("group", { name: connection.name })).toBeNull();
  expect(view.screen.getByRole("group", { name: other.name })).toBeTruthy();
  expect(view.sent(`POST ${path}/disconnect`)).toEqual([target]);
});

test("disconnect success is not shown if readback still lists the connection", async () => {
  const view = mount({ [`GET ${path}`]: saved, [`POST ${path}/disconnect`]: () => status(204) });
  await click(view, "Manage");
  await click(view, "Remove connection");
  await click(view, "Remove");
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect(view.screen.getByRole("group", { name: connection.name })).toBeTruthy();
});

test("a stale removal presents the current accounts and does not reuse the old confirmation", async () => {
  const other = { ...connection, id: connection.revision, name: "Workshop Prusa" };
  const view = mount({ [`GET ${path}`]: saved, [`POST ${path}/disconnect`]: () => status(409) });
  await click(view, "Manage");
  await click(view, "Remove connection");
  view.route(`GET ${path}`, () => accounts([other]));
  await click(view, "Remove");
  expect((await view.screen.findByRole("alert")).dataset["error"]).toBe("stale");
  expect(view.screen.queryByRole("dialog")).toBeNull();
  expect(view.screen.queryByRole("group", { name: connection.name })).toBeNull();
  expect(view.screen.getByRole("group", { name: other.name })).toBeInstanceOf(HTMLElement);
});

test("a test against a replaced connection shows the latest account without certifying it", async () => {
  const replacement = { ...connection, revision: connection.id, name: "Replacement" };
  const view = mount({ [`GET ${path}`]: saved, [`POST ${path}/test`]: () => status(204) });
  await click(view, "Manage");
  view.route(`GET ${path}`, () => accounts([replacement]));
  await click(view, "Test connection");
  expect((await view.screen.findByRole("alert")).dataset["error"]).toBe("stale");
  expect(view.screen.queryByRole("dialog")).toBeNull();
  expect(view.screen.queryByRole("status")).toBeNull();
  expect(view.screen.getByRole("group", { name: replacement.name })).toBeInstanceOf(HTMLElement);
});

test("trimmed duplicate name is blocked locally and a server conflict refreshes the account list", async () => {
  const view = mount({
    [`GET ${path}`]: saved,
    [`POST ${path}/connect`]: () => Response.json({ code: "prusa_duplicate" }, { status: 409 }),
  });
  await click(view, "Connect");
  const input = await view.screen.findByRole("textbox", { name: "Connection name" });
  const dialog = within(view.screen.getByRole("dialog", { name: "Prusa account" }));
  expect(dialog.getAllByRole("textbox")).toEqual([input]);
  expect(dialog.queryByLabelText(/password|token|code/i)).toBeNull();
  expect(dialog.getByRole<HTMLButtonElement>("button", { name: "Connect on Prusa’s site" }).disabled).toBe(true);
  fireEvent.input(input, { target: { value: " home PRUSA " } });
  await view.element.updateComplete;
  const submitButton = view.screen.getByRole<HTMLButtonElement>("button", { name: "Connect on Prusa’s site" });
  expect(submitButton.disabled).toBe(true);
  await submit(view, "Connect on Prusa’s site");
  expect(view.sent(`POST ${path}/connect`)).toEqual([]);
  fireEvent.input(input, { target: { value: " Studio " } });
  await waitFor(() => expect(submitButton.disabled).toBe(false));
  const other = { ...connection, id: connection.revision, name: "Studio" };
  view.route(`GET ${path}`, () => accounts([connection, other]));
  await submit(view, "Connect on Prusa’s site");
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("duplicate");
  expect(view.screen.queryByRole("dialog")).toBeNull();
  expect(view.screen.getByRole("group", { name: other.name })).toBeTruthy();
  expect(view.sent(`POST ${path}/connect`)).toEqual([{ name: "Studio", return_to: "general" }]);
});

test("changing category suspends a Prusa dialog and returning restores its unsent draft", async () => {
  const view = mount({ [`GET ${path}`]: saved });
  await click(view, "Connect");
  const dialog = await view.screen.findByRole<HTMLDialogElement>("dialog", { name: "Prusa account" });
  const input = within(dialog).getByRole<HTMLInputElement>("textbox", { name: "Connection name" });
  fireEvent.input(input, { target: { value: "Studio" } });
  await view.element.updateComplete;
  view.element.settings = { ...view.settings, visible: false };
  await view.element.updateComplete;
  expect(dialog.open).toBe(false);
  view.element.settings = view.settings;
  const restored = await view.screen.findByRole<HTMLDialogElement>("dialog", { name: "Prusa account" });
  expect(restored.open).toBe(true);
  expect(within(restored).getByRole<HTMLInputElement>("textbox", { name: "Connection name" }).value).toBe("Studio");
  expect(view.sent(`POST ${path}/connect`)).toEqual([]);
});

test("reconnect keeps the same name and revision and hands off only to the allowed endpoint", async () => {
  const authorization = "https://mcp.prusa3d.com/authorize?fixture=approved";
  const view = mount({
    [`GET ${path}`]: () => accounts([{ ...connection, status: "expired" }]),
    [`POST ${path}/connect`]: () => Response.json({ authorization_url: "https://fixture.invalid/authorize?code=1" }),
  });
  const location = view.document.defaultView?.location;
  if (!location) throw new Error("Fixture has no navigation target");
  using assign = spyOn(location, "assign").mockImplementation(() => {});
  await click(view, "Manage");
  await click(view, "Reconnect");
  const input = await view.screen.findByRole<HTMLInputElement>("textbox", { name: "Connection name" });
  expect(input.value).toBe(connection.name);
  await submit(view, "Connect on Prusa’s site");
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("unreachable");
  expect(assign).not.toHaveBeenCalled();
  view.route(`POST ${path}/connect`, () => Response.json({ authorization_url: authorization }));
  await submit(view, "Connect on Prusa’s site");
  await waitFor(() => expect(assign).toHaveBeenCalledWith(authorization));
  expect(view.screen.queryByRole("dialog")).toBeNull();
  expect(view.sent(`POST ${path}/connect`)[1]).toEqual({ ...target, name: connection.name, return_to: "general" });
});
