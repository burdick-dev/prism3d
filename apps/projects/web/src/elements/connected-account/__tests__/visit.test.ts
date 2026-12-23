import { afterEach, expect, test } from "bun:test";
import { fireEvent, waitFor } from "@testing-library/dom";
import { authorize, cleanup, connected, empty, fixture, settingsPath } from "./fixture";

afterEach(cleanup);

function returnAddress(outcome: string) {
  return new URL(`/settings?category=projects&community=${outcome}#community-accounts`, window.location.origin);
}

test.each([
  ["failed", /could not connect/i],
  ["limited", /request limit.*later/i],
  ["cancelled", /cancelled/i],
  ["stale", /connection changed/i],
] as const)("a %s callback explains the outcome without replacing verified status", async (outcome, message) => {
  const { doc, ui, row, view } = fixture({ body: connected }, { returnUrl: returnAddress(outcome) });
  await ui.findByRole("alert");
  expect(row().getByText("Connected")).toBeTruthy();
  expect(row().getByText(message)).toBeTruthy();
  expect(row().getByRole("alert").getAttribute("data-error")).toBe(outcome);
  expect(view.location.pathname + view.location.search + view.location.hash).toBe(settingsPath);
  expect(doc.activeElement).toBe(row().getByText("MyMiniFactory"));
});

test.each(["connected", "constructor", "private-detail", "failed&community=limited"])(
  "the outcome %s cannot certify a grant or display untrusted detail",
  async (value) => {
    const { ui, row } = fixture({ body: empty }, { returnUrl: returnAddress(value) });
    await ui.findByText("Not connected");
    expect(row().queryByText(/^(connected|verified)$|private-detail/i)).toBeNull();
    expect(row().queryByRole("alert")).toBeNull();
  },
);

test("a hidden return waits for the first visible visit, then never replays across a new visit", async () => {
  const { shown, doc, ui, view, requests, setSettings, replaceVisit } = fixture(
    { status: 404 },
    { visible: false, returnUrl: returnAddress("cancelled") },
  );
  await shown.updateComplete;
  expect(view.location.pathname + view.location.search + view.location.hash).toBe(settingsPath);
  expect(ui.queryByRole("group", { name: "MyMiniFactory" })).toBeNull();
  expect(requests).toEqual([]);
  await setSettings({ visible: true });
  await ui.findByText("MyMiniFactory sign-in was cancelled.");
  expect(doc.activeElement).toBe(ui.getByText("MyMiniFactory"));
  const link = doc.createElement("button");
  doc.body.append(link);
  link.focus();
  await replaceVisit({ visible: true });
  await ui.findByRole("group", { name: "MyMiniFactory" });
  expect(ui.queryByRole("alert")).toBeNull();
  expect(doc.activeElement).toBe(link);
  link.remove();
  expect(view.history.state).toBeNull();
  expect(view.sessionStorage.length).toBe(0);
});

test("the account section is inert when Projects is absent or the deployment is standalone Filament", async () => {
  const { shown, ui, requests, setSettings } = fixture({ body: connected }, { installed: [] });
  await shown.updateComplete;
  await setSettings({ installed: [{ id: "projects", settingsSections: [] }], standaloneFilament: true });
  expect(ui.queryByRole("group", { name: "MyMiniFactory" })).toBeNull();
  expect(requests).toEqual([]);
});

test("a Library readiness read reports manageability without showing General or consuming its callback", async () => {
  const reported = Promise.withResolvers<boolean>();
  const { doc, shown, requests, ui, setSettings } = fixture(
    { body: connected },
    {
      visible: false,
      returnUrl: returnAddress("cancelled"),
      reportAvailable: reported.resolve,
    },
  );
  shown.readWhileHidden = true;
  expect(await reported.promise).toBe(true);
  expect(ui.queryByRole("group", { name: "MyMiniFactory" })).toBeNull();
  expect(doc.activeElement).toBe(doc.body);
  await setSettings({ visible: true });
  expect(ui.getByRole("alert").getAttribute("data-error")).toBe("cancelled");
  expect(requests).toHaveLength(1);
});

test("a category change closes the modal without saving; returning restores it within the visit", async () => {
  const { ui, dialog, writes, setSettings } = fixture({ body: connected });
  await dialog("Disconnect");
  const suspended = ui.getByRole("dialog");
  await setSettings({ visible: false });
  expect(ui.queryByRole("dialog")).toBeNull();
  expect(suspended).toHaveProperty("open", false);
  await setSettings({ visible: true });
  await ui.findByRole("dialog", { name: "Disconnect MyMiniFactory?" });
  expect(writes()).toEqual([]);
});

test("a replacement account visit never reopens the previous confirmation", async () => {
  const { ui, dialog, route, writes, replaceVisit } = fixture({ body: connected });
  await dialog("Disconnect");
  const suspended = ui.getByRole("dialog");
  route("read", { body: empty });
  await replaceVisit();
  await ui.findByRole("button", { name: "Connect" });
  expect(suspended).toHaveProperty("open", false);
  expect(ui.queryByRole("dialog")).toBeNull();
  expect(writes()).toEqual([]);
});

test("a runtime sign-out closes the dialog and removes the previously admitted account", async () => {
  const { doc, ui, runtime, dialog, requests } = fixture({ body: connected });
  await dialog("Disconnect");
  runtime.setSession(null);
  expect((await ui.findByRole("alert")).getAttribute("data-error")).toBe("signed_out");
  expect(ui.queryByRole("dialog")).toBeNull();
  expect(ui.queryByRole("time")).toBeNull();
  expect(ui.queryByRole("button")).toBeNull();
  expect(doc.activeElement).toBe(ui.getByText("MyMiniFactory"));
  expect(requests).toHaveLength(1);
});

test("a new runtime profile stays private until Settings supplies its matching session", async () => {
  const { context, ui, runtime, shown, route, setSettings } = fixture({ body: connected });
  await ui.findByText("Connected");
  route("read", { body: empty });
  const session = { ...context.session, epoch: 2, access: { ...context.session.access, profile: "next-profile" } };
  runtime.setSession(session);
  await shown.updateComplete;
  expect(ui.getByText("Loading connection…")).toBeTruthy();
  expect(ui.queryByRole("time")).toBeNull();
  expect(ui.queryByRole("button")).toBeNull();
  await setSettings({ session });
  await ui.findByRole("button", { name: "Connect" });
});

test("a late consent reply from an old session never redirects or restores its draft", async () => {
  const { context, ui, runtime, dialog, route, requests, providerNavigation, setSettings } = fixture({ body: empty });
  const reply = Promise.withResolvers<{ body: { authorization_url: string } }>();
  route("connect", () => reply.promise);
  const consent = await dialog("Connect");
  fireEvent.click(consent.getByRole("button", { name: "Continue on MyMiniFactory" }));
  await waitFor(() => expect(requests).toHaveLength(2));
  const session = { ...context.session, epoch: 2 };
  runtime.setSession(session);
  await setSettings({ session });
  reply.resolve({ body: { authorization_url: authorize } });
  await ui.findByRole("button", { name: "Connect" });
  expect(ui.queryByRole("dialog")).toBeNull();
  expect(ui.queryByRole("alert")).toBeNull();
  expect(providerNavigation).toEqual([]);
});

test("hiding General detaches its pending read; the next visit ignores its late reply", async () => {
  const first = Promise.withResolvers<{ body: typeof connected }>();
  const { shown, ui, route, requests, setSettings } = fixture({ body: empty }, { visible: false });
  route("read", () => first.promise);
  await setSettings({ visible: true });
  await ui.findByText("Loading connection…");
  await setSettings({ visible: false });
  expect(requests[0]?.init.signal?.aborted).toBe(true);
  route("read", { body: empty });
  await setSettings({ visible: true });
  await ui.findByText("Not connected");
  first.resolve({ body: connected });
  await shown.updateComplete;
  expect(ui.queryByText("Connected")).toBeNull();
});
