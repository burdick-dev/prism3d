import { afterEach, expect, test } from "bun:test";
import { fireEvent, waitFor } from "@testing-library/dom";
import { cleanup, connected, empty, expired, fixture, revision } from "./fixture";

afterEach(cleanup);

test.each([
  [429, "limited"],
  [502, "update_failed"],
  [503, "update_failed"],
  [200, "update_failed"],
] as const)("an inconclusive test (%i) keeps the checked time and offers another check", async (status, code) => {
  const { ui, row, route, writes, requests } = fixture({ body: connected });
  route("test", { status, body: { error: "private detail" } });
  const check = await ui.findByRole("button", { name: "Test connection" });
  fireEvent.click(check);
  const alert = await ui.findByRole("alert");
  expect(alert.getAttribute("data-error")).toBe(code);
  expect(alert.textContent).not.toContain("private detail"); // allow-text-assert: the server's detail is absent
  expect(row().getByText("Connected")).toBeTruthy();
  expect(row().getByRole("time").getAttribute("datetime")).toBe("2025-01-01T12:00:00.000Z");
  expect(requests).toHaveLength(2);
  route("test", { status: 204 });
  route("read", { body: { ...connected, checked_at: 1_735_732_860 } });
  fireEvent.click(check);
  await row().findByText("Connection test passed.");
  expect(row().getByRole("time").getAttribute("datetime")).toBe("2025-01-01T12:01:00.000Z");
  expect(ui.queryByRole("alert")).toBeNull();
  expect(writes().map(revision)).toEqual([{ revision: "second" }, { revision: "second" }]);
});

test.each(["", "/api/hassio_ingress/fixture"])(
  "write denial starts workshop sign-in only outside Supervisor ingress (%s)",
  async (ingressPath) => {
    const { ui, route, loginNavigation, providerNavigation } = fixture({ body: connected }, { ingressPath });
    route("test", { status: 401 });
    fireEvent.click(await ui.findByRole("button", { name: "Test connection" }));
    expect((await ui.findByRole("alert")).getAttribute("data-error")).toBe("signed_out");
    expect(loginNavigation).toEqual(
      ingressPath ? [] : ["/login?next=%2Fsettings%3Fcategory%3Dgeneral%23connected-accounts"],
    );
    expect(providerNavigation).toEqual([]);
  },
);

test.each([204, 410])("a test (%i) re-reads the account instead of assuming the grant is valid", async (status) => {
  const { ui, row, route } = fixture({ body: connected });
  const check = await ui.findByRole("button", { name: "Test connection" });
  route("test", { status });
  route("read", { body: expired });
  fireEvent.click(check);
  await row().findByText("Sign-in expired");
  expect(row().getByRole("button", { name: "Reconnect" })).toBeTruthy();
  expect(row().queryByText(/passed/i)).toBeNull();
});

test.each([connected, expired])("a disabled integration allows only confirmed local removal (%j)", async (saved) => {
  const { doc, ui, row, dialog, route, writes } = fixture({ body: { ...saved, enabled: false } });
  const disconnect = await ui.findByRole("button", { name: "Disconnect" });
  expect(ui.getAllByRole("button")).toEqual([disconnect]);
  const confirmation = await dialog("Disconnect");
  const warning = confirmation.getByRole("note");
  expect(warning.dataset["consequence"]).toBe("local-disconnect");
  expect(warning.textContent?.trim().length).toBeGreaterThan(0);
  fireEvent(ui.getByRole("dialog"), new Event("cancel", { cancelable: true }));
  await waitFor(() => expect(ui.queryByRole("dialog")).toBeNull());
  expect(doc.activeElement).toBe(disconnect);
  expect(writes()).toEqual([]);
  const again = await dialog("Disconnect");
  route("disconnect", { status: 204 });
  route("read", { body: { ...empty, enabled: false } });
  fireEvent.click(again.getByRole("button", { name: "Disconnect" }));
  const guide = await row().findByRole("button", { name: "Open the setup guide" });
  expect(row().getAllByRole("button")).toEqual([guide]);
  expect(row().getByRole("status").textContent?.trim().length).toBeGreaterThan(0);
  expect(writes().map(revision)).toEqual([{ revision: saved.revision }]);
});

test("a stale disconnect refreshes and requires confirmation for the current revision", async () => {
  const { ui, row, dialog, route, writes } = fixture({ body: connected });
  const first = await dialog("Disconnect");
  route("disconnect", { status: 409 });
  route("read", { body: expired });
  fireEvent.click(first.getByRole("button", { name: "Disconnect" }));
  expect((await ui.findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect(ui.queryByRole("dialog")).toBeNull();
  expect(row().getByText(/sign-in expired/i)).toBeTruthy();
  const again = await dialog("Disconnect");
  route("disconnect", { status: 204 });
  route("read", { body: empty });
  fireEvent.click(again.getByRole("button", { name: "Disconnect" }));
  await row().findByText(/Disconnected in Prism3D/);
  expect(row().getByText("Not connected")).toBeTruthy();
  expect(row().getByText(/revoke.*MyMiniFactory/i)).toBeTruthy();
  expect(writes().map(revision)).toEqual([{ revision: "second" }, { revision: "third" }]);
});

test("an unsuccessful confirmation read keeps the old checked time and blocks changes until retry", async () => {
  const { ui, row, route, requests } = fixture({ body: connected });
  const check = await ui.findByRole("button", { name: "Test connection" });
  route("test", { status: 204 });
  route("read", { status: 503 });
  fireEvent.click(check);
  expect((await ui.findByRole("alert")).getAttribute("data-error")).toBe("outdated_load_failed");
  expect(row().queryByRole("button", { name: "Disconnect" })).toBeNull();
  expect(row().getByRole("time").getAttribute("datetime")).toBe("2025-01-01T12:00:00.000Z");
  expect(requests).toHaveLength(3);
  route("read", { body: empty });
  fireEvent.click(row().getByRole("button", { name: /retry/i }));
  await row().findByText("Not connected");
  expect(ui.queryByRole("alert")).toBeNull();
});

test("a successful test cannot certify a replacement returned by the confirmation read", async () => {
  const { ui, row, route } = fixture({ body: connected });
  const check = await ui.findByRole("button", { name: "Test connection" });
  route("test", { status: 204 });
  route("read", { body: { ...connected, revision: "replaced" } });
  fireEvent.click(check);
  expect((await ui.findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect(row().queryByText(/passed/i)).toBeNull();
  expect(row().getByText("Connected")).toBeTruthy();
});

test("an unchanged checked-at second can still be confirmed by a new read", async () => {
  const { ui, route, requests } = fixture({ body: connected });
  route("test", { status: 204 });
  fireEvent.click(await ui.findByRole("button", { name: "Test connection" }));
  await ui.findByText("Connection test passed.");
  expect(requests).toHaveLength(3);
});
