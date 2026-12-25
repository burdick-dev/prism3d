import { afterEach, expect, test } from "bun:test";
import { fireEvent, waitFor } from "@testing-library/dom";
import { openSetupGuide } from "../../../__tests__/setup-guide";
import { authorize, cleanup, connected, empty, expired, fixture, path, revision } from "./fixture";

afterEach(cleanup);

test.each([{ status: 404 }, { body: { ...empty, enabled: false } }])(
  "an unavailable integration offers no credentials or sign-in actions (%j)",
  async (reply) => {
    const { shown, ui, row } = fixture(reply);
    await ui.findByRole("group", { name: "MyMiniFactory" });
    const account = row();
    if (reply.status === 404) {
      await waitFor(() => expect(account.queryByRole("status")).toBeNull());
      expect(ui.queryByRole("button")).toBeNull();
    } else {
      const guide = await account.findByRole("button", { name: "Open the setup guide" });
      expect(ui.getAllByRole("button")).toEqual([guide]);
      expect(openSetupGuide(shown, guide)).toEqual(["projects.model-communities#enable-myminifactory-as-an-operator"]);
    }
    expect(shown.shadowRoot).toBeNull();
    expect(ui.queryByRole("heading", { name: "Connected accounts" })).toBeNull();
    for (const name of ["Bambu Cloud (MakerWorld)", "Thingiverse", "Snapmaker Space"]) {
      expect(ui.getByRole("group", { name }).hidden).toBe(false);
    }
    expect(ui.queryByRole("textbox")).toBeNull();
    expect(ui.queryByLabelText(/password|api key|token/i)).toBeNull();
  },
);

test("only MyMiniFactory offers verification, and cancelling disclosure leaves the account alone", async () => {
  const { doc, ui, dialog, writes, providerNavigation } = fixture({ body: empty });
  const connect = await ui.findByRole("button", { name: "Connect" });
  expect(ui.getAllByRole("button")).toEqual([connect]);
  const consent = await dialog("Connect");
  expect(consent.getByText(/account verification only/i)).toBeTruthy();
  expect(consent.getByText(/basic.*private data.*on your behalf/i)).toBeTruthy();
  expect(consent.getByText(/downloads.*imports.*printer access/i)).toBeTruthy();
  expect(consent.getByText(/sign in.*MyMiniFactory.*verification/i)).toBeTruthy();
  expect(consent.queryByRole("textbox")).toBeNull();
  fireEvent.click(consent.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(ui.queryByRole("dialog")).toBeNull());
  expect(doc.activeElement).toBe(connect);
  expect(writes()).toEqual([]);
  expect(providerNavigation).toEqual([]);
});

test("an installed owner outage shows retry and uses only its account route", async () => {
  const ingressPath = "/api/hassio_ingress/fixture";
  const { ui, row, route, requests } = fixture({ status: 503 }, { ingressPath });
  const retry = await ui.findByRole("button", { name: "Retry account status" });
  expect(row().getByRole("alert").getAttribute("data-error")).toBe("load_failed");
  route("read", { body: connected });
  fireEvent.click(retry);
  await row().findByText("Connected");
  expect(row().getByRole("time").getAttribute("datetime")).toBe("2025-01-01T12:00:00.000Z");
  expect(requests.map(({ url }) => url)).toEqual([ingressPath + path, ingressPath + path]);
  expect(requests[0]?.init).toMatchObject({ cache: "no-store", redirect: "error", credentials: "same-origin" });
});

test("a published account section with no runtime address reports a local failure without probing the network", async () => {
  const { ui, requests, row } = fixture({ body: connected }, {}, []);
  expect((await ui.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  expect(row().queryByText("Not available yet")).toBeNull();
  expect(row().queryByRole("button", { name: "Reconnect" })).toBeNull();
  expect(requests).toEqual([]);
});

test("an unreadable consent response stays off-screen and never opens the provider", async () => {
  const { ui, row, route, dialog, providerNavigation } = fixture({ body: connected });
  const consent = await dialog("Reconnect");
  route("connect", new Response("Invalid JSON with private response detail", { status: 200 }));
  fireEvent.click(consent.getByRole("button", { name: "Continue on MyMiniFactory" }));
  expect((await ui.findByRole("alert")).getAttribute("data-error")).toBe("update_failed");
  expect(ui.queryByText(/private response detail/)).toBeNull(); // allow-text-assert: the server's detail is absent
  expect(row().getByText("Connected")).toBeTruthy();
  expect(providerNavigation).toEqual([]);
});

test.each([
  null,
  { ...empty, enabled: "false" },
  { ...empty, status: "unknown" },
  { ...connected, checked_at: 1e20 },
  { ...empty, revision: "" },
])("malformed settings cannot enable an account (%j)", async (body) => {
  const { ui, row } = fixture({ body });
  await ui.findByRole("alert");
  expect(row().queryByRole("button", { name: /connect/i })).toBeNull();
});

test.each([
  [401, "signed_out"],
  [429, "limited"],
] as const)(
  "an optional account read (%i) does not redirect or claim the integration is disabled",
  async (status, code) => {
    const { ui, row, loginNavigation, providerNavigation } = fixture({ status });
    expect((await ui.findByRole("alert")).getAttribute("data-error")).toBe(code);
    expect(row().queryByText(/not available/i)).toBeNull();
    expect(Boolean(row().queryByRole("button", { name: /retry/i }))).toBe(status === 429);
    expect(loginNavigation).toEqual([]);
    expect(providerNavigation).toEqual([]);
  },
);

test("reconnect confirms before handing off, waits for the response, and opens it in the current tab", async () => {
  const { ui, row, route, dialog, writes, providerNavigation } = fixture({ body: expired });
  const reply = Promise.withResolvers<{ body: { authorization_url: string } }>();
  route("connect", () => reply.promise);
  await ui.findByText("Sign-in expired");
  expect(row().queryByRole("button", { name: "Test connection" })).toBeNull();
  const consent = await dialog("Reconnect");
  expect(writes()).toEqual([]);
  const confirm = consent.getByRole("button", { name: "Continue on MyMiniFactory" });
  fireEvent.click(confirm);
  try {
    await consent.findByText(/waiting/i);
    expect(confirm).toHaveProperty("disabled", true);
    fireEvent(ui.getByRole("dialog"), new Event("cancel", { cancelable: true }));
    expect(ui.getByRole("dialog")).toHaveProperty("open", true);
    expect(providerNavigation).toEqual([]);
  } finally {
    reply.resolve({ body: { authorization_url: authorize } });
  }
  await waitFor(() => expect(providerNavigation).toEqual([authorize]));
  expect(writes().map(revision)).toEqual([{ revision: "third" }]);
});

test.each([
  "http://auth.myminifactory.com/web/authorize?a=b",
  "https://auth.myminifactory.com.example/web/authorize?a=b",
  "https://someone@auth.myminifactory.com/web/authorize?a=b",
  "https://auth.myminifactory.com:443/web/authorize?a=b",
  "https://auth.myminifactory.com/other/../web/authorize?a=b",
  `${authorize}#fragment`,
  `${authorize}\n`,
  `${authorize}%XZ`,
  null,
])("reconnect refuses an unexpected authorization target (%s)", async (authorization_url) => {
  const { ui, row, route, dialog, providerNavigation } = fixture({ body: connected });
  route("connect", { body: { authorization_url } });
  const consent = await dialog("Reconnect");
  expect(consent.getByText(/current connection stays/i)).toBeTruthy();
  fireEvent.click(consent.getByRole("button", { name: "Continue on MyMiniFactory" }));
  const alert = await ui.findByRole("alert");
  expect(alert.getAttribute("data-error")).toBe("update_failed");
  expect(alert.textContent).not.toContain("authorize"); // allow-text-assert: the untrusted target is absent
  expect(providerNavigation).toEqual([]);
  expect(row().getByText("Connected")).toBeTruthy();
});
