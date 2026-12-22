import { expect, test } from "bun:test";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { nth } from "../../../__tests__/items";
import { settings, settingsPath } from "../../../projects/__tests__/fixtures";
import { homeAssistantApi } from "../../__tests__/home-assistant-fixtures";
import { Settings } from "../../settings";

const path = "/api/projects/community-accounts/myminifactory";
const read = `GET ${path}`;
const empty = { enabled: true, status: "not_connected", checked_at: null, revision: "0" };
const connected = { ...empty, status: "connected", checked_at: 1_735_732_800, revision: "second" };
const expired = { ...connected, status: "expired", revision: "third" };
const authorize = "https://auth.myminifactory.com/web/authorize?response_type=code&scope=basic";

type Reply = { status?: number; body?: unknown };

async function open(reply: Reply, discover: Reply = { body: settings }) {
  const api = homeAssistantApi();
  api.route(`GET ${settingsPath}`, discover);
  api.route(read, reply);
  if (!window.location.hash) window.history.replaceState(null, "", "/settings?category=general#connected-accounts");
  render(<Settings />);
  const user = userEvent.setup();
  const accounts = within(await screen.findByRole("region", { name: "Connected accounts" }));
  const account = within(accounts.getByRole("group", { name: "MyMiniFactory" }));
  async function dialog(name: string) {
    await user.click(await account.findByRole("button", { name }));
    return within(await screen.findByRole("dialog", { name: /MyMiniFactory/ }));
  }
  return { api, user, accounts, account, dialog };
}

test.each([{ status: 404 }, { body: { ...empty, enabled: false } }])(
  "an installation without integrations explains the fallback without asking for credentials (%j)",
  async (reply) => {
    const { accounts, account } = await open(reply);
    if (reply.status === 404) {
      expect(await account.findByText(/not available/i)).toBeTruthy();
    } else {
      expect(await account.findByText(/Setup required on the workshop server/)).toBeTruthy();
      expect(account.getByRole("link", { name: "Open the setup guide" }).getAttribute("href")).toContain(
        "#enable-myminifactory-as-an-operator",
      );
    }
    expect(accounts.getByText("Your profile")).toBeTruthy();
    expect(accounts.getByText("Bambu Cloud (MakerWorld)")).toBeTruthy();
    expect(accounts.getByText("Prusa Connect")).toBeTruthy();
    expect(accounts.getByText("Thingiverse")).toBeTruthy();
    expect(accounts.getByText("Snapmaker Space")).toBeTruthy();
    expect(accounts.getByText(/use your Snapmaker account/i)).toBeTruthy();
    expect(accounts.getByText("MyMiniFactory")).toBeTruthy();
    expect(accounts.getByText(/without an account/i)).toBeTruthy();
    expect(accounts.queryByRole("button")).toBeNull();
    expect(accounts.queryByLabelText(/password|api key|token/i)).toBeNull();
  },
);

test("only MyMiniFactory offers verification, even when search and storage settings are unavailable", async () => {
  const { accounts, account, dialog, user, api } = await open({ body: empty }, { status: 503 });
  expect(await account.findByText("Not connected")).toBeTruthy();
  expect(accounts.getAllByRole("button").map((button) => button.textContent)).toEqual(["Connect"]);
  expect(accounts.getAllByText(/not available yet/i)).toHaveLength(3);
  const consent = await dialog("Connect");
  expect(consent.getByText(/account verification only/i)).toBeTruthy();
  expect(consent.getByText(/basic.*private data.*on your behalf/i)).toBeTruthy();
  expect(consent.getByText(/downloads.*imports.*printer access/i)).toBeTruthy();
  expect(consent.getByText(/sign in.*MyMiniFactory.*verification/i)).toBeTruthy();
  expect(consent.queryByRole("textbox")).toBeNull();
  expect(consent.queryByLabelText(/password|token|code/i)).toBeNull();
  await user.click(consent.getByRole("button", { name: "Cancel" }));
  expect(api.sent("POST", `${path}/connect`)).toEqual([]);
  expect(api.navigations()).toEqual([]);
});

test("account load errors leave provider actions available and retry only the account", async () => {
  const { account, api, user } = await open({ status: 503 });
  const retry = await account.findByRole("button", { name: /retry/i });
  api.route(read, { body: connected });
  await user.click(retry);
  expect(await account.findByText("Connected")).toBeTruthy();
  expect(account.getByRole("time").getAttribute("datetime")).toBe("2025-01-01T12:00:00.000Z");
  await user.click(screen.getByRole("link", { name: "Library" }));
  const brave = within(screen.getByRole("group", { name: "Brave Search" }));
  expect(brave.getByRole("button", { name: "Manage" })).toBeTruthy();
});

test("an optional read never forces workshop sign-in", async () => {
  const { account, api } = await open({ status: 401 });
  expect(await account.findByText(/sign in.*workshop/i)).toBeTruthy();
  expect(account.queryByRole("button")).toBeNull();
  expect(api.navigations()).toEqual([]);
});

test.each([
  { ...empty, enabled: "false" },
  { ...empty, status: "unknown" },
  { ...connected, checked_at: 1e20 },
  { ...empty, revision: "" },
])("malformed settings cannot enable an account (%j)", async (body) => {
  const { account } = await open({ body });
  expect(await account.findByRole("alert")).toBeTruthy();
  expect(account.queryByRole("button", { name: /connect/i })).toBeNull();
});

test("an expired connection waits for sign-in to start and hands off in the same tab", async () => {
  const { account, api, user, dialog } = await open({ body: expired });
  expect(await account.findByText(/sign-in expired/i)).toBeTruthy();
  expect(account.queryByRole("button", { name: "Test connection" })).toBeNull();
  const consent = await dialog("Reconnect");
  const pending = Promise.withResolvers<{ body: { authorization_url: string } }>();
  api.route(`POST ${path}/connect`, () => pending.promise);
  const start = consent.getByRole("button", { name: /on MyMiniFactory/i });
  await user.click(start);
  try {
    expect(consent.getByText(/waiting/i)).toBeTruthy();
    expect(start).toHaveProperty("disabled", true);
    expect(api.navigations()).toEqual([]);
  } finally {
    pending.resolve({ body: { authorization_url: authorize } });
  }
  await waitFor(() => expect(api.navigations()).toEqual([authorize]));
  const request = nth(api.sent("POST", `${path}/connect`), 0);
  expect(request.body).toEqual({ revision: "third" });
  expect(request.headers.get("Content-Type")).toBe("application/json");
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
])(
  "replacement refuses an unexpected authorization target (%s), keeps it off the screen and keeps the saved account",
  async (authorization_url) => {
    const { account, api, user, dialog } = await open({ body: connected });
    api.route(`POST ${path}/connect`, { body: { authorization_url } });
    const consent = await dialog("Reconnect");
    await user.click(consent.getByRole("button", { name: /on MyMiniFactory/i }));
    const alert = await screen.findByRole("alert");
    expect(alert.getAttribute("data-error")).toBe("update_failed");
    expect(alert.textContent).not.toContain("authorize"); // allow-text-assert: the untrusted target is absent
    expect(api.navigations()).toEqual([]);
    expect(account.getByText("Connected")).toBeTruthy();
  },
);

test.each([
  [429, "limited"],
  [502, "update_failed"],
  [503, "update_failed"],
  [200, "update_failed"],
] as const)(
  "an inconclusive test (%i) leaves the last verified time, keeps the server's detail absent and offers another test",
  async (status, code) => {
    const { account, api, user } = await open({ body: connected });
    api.route(`POST ${path}/test`, { status, body: { error: "private detail" } });
    const check = await account.findByRole("button", { name: "Test connection" });
    await user.click(check);
    const alert = await account.findByRole("alert");
    expect(alert.getAttribute("data-error")).toBe(code);
    expect(alert.textContent).not.toContain("private detail"); // allow-text-assert: the server's detail is absent
    expect(account.getByText("Connected")).toBeTruthy();
    expect(account.getByRole("time").getAttribute("datetime")).toBe("2025-01-01T12:00:00.000Z");
    api.route(`POST ${path}/test`, { status: 204 });
    api.route(read, { body: { ...connected, checked_at: 1_735_732_860 } });
    await user.click(check);
    await waitFor(() => expect(account.getByRole("time").getAttribute("datetime")).toBe("2025-01-01T12:01:00.000Z"));
    expect(account.queryByRole("alert")).toBeNull();
    expect(nth(api.sent("POST", `${path}/test`), 0).body).toEqual({ revision: "second" });
  },
);

test("a lost workshop session during a write starts workshop sign-in, not provider sign-in", async () => {
  const { account, api, user } = await open({ body: connected });
  api.route(`POST ${path}/test`, { status: 401 });
  await user.click(await account.findByRole("button", { name: "Test connection" }));
  await waitFor(() =>
    expect(api.navigations()).toEqual(["/login?next=%2Fsettings%3Fcategory%3Dgeneral%23connected-accounts"]),
  );
});

test.each([204, 410])(
  "a test (%i) refreshes the saved state rather than assuming the account works",
  async (status) => {
    const { account, api, user } = await open({ body: connected });
    const check = await account.findByRole("button", { name: "Test connection" });
    api.route(`POST ${path}/test`, { status });
    api.route(read, { body: expired });
    await user.click(check);
    expect(await account.findByText(/sign-in expired/i)).toBeTruthy();
    expect(account.getByRole("button", { name: "Reconnect" })).toBeTruthy();
    expect(account.queryByText(/passed/i)).toBeNull();
  },
);

test.each([connected, expired])("a disabled integration allows only confirmed local removal (%j)", async (saved) => {
  const { account, api, dialog, user } = await open({ body: { ...saved, enabled: false } });
  await account.findByRole("button", { name: "Disconnect" });
  expect(account.getAllByRole("button")).toHaveLength(1);
  const confirmation = await dialog("Disconnect");
  expect(confirmation.getByText(/account verification/i)).toBeTruthy();
  expect(confirmation.getByText(/revoke.*MyMiniFactory/i)).toBeTruthy();
  await user.click(confirmation.getByRole("button", { name: "Cancel" }));
  expect(api.sent("POST", `${path}/disconnect`)).toEqual([]);
  const again = await dialog("Disconnect");
  api.route(`POST ${path}/disconnect`, { status: 204 });
  api.route(read, { body: { ...empty, enabled: false } });
  await user.click(again.getByRole("button", { name: "Disconnect" }));
  expect(await account.findByText(/Setup required on the workshop server/)).toBeTruthy();
  expect(account.getByText(/Disconnected in Prism3D/)).toBeTruthy();
  expect(account.queryByRole("button")).toBeNull();
  expect(nth(api.sent("POST", `${path}/disconnect`), 0).body).toEqual({ revision: saved.revision });
});

test("a stale disconnect refreshes and requires confirmation for the new revision", async () => {
  const { account, api, dialog, user } = await open({ body: connected });
  const first = await dialog("Disconnect");
  api.route(`POST ${path}/disconnect`, { status: 409 });
  api.route(read, { body: expired });
  await user.click(first.getByRole("button", { name: "Disconnect" }));
  expect((await account.findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(account.getByText(/sign-in expired/i)).toBeTruthy();
  const again = await dialog("Disconnect");
  api.route(`POST ${path}/disconnect`, { status: 204 });
  api.route(read, { body: empty });
  await user.click(again.getByRole("button", { name: "Disconnect" }));
  expect(await account.findByText("Not connected")).toBeTruthy();
  expect(api.sent("POST", `${path}/disconnect`).map(({ body }) => body)).toEqual([
    { revision: "second" },
    { revision: "third" },
  ]);
  expect(account.getByText(/revoke.*MyMiniFactory/i)).toBeTruthy();
});

test("a failed refresh marks the last answer stale and blocks actions until reloaded", async () => {
  const { account, api, user } = await open({ body: connected });
  api.route(`POST ${path}/test`, { status: 204 });
  api.route(read, { status: 503 });
  await user.click(await account.findByRole("button", { name: "Test connection" }));
  expect((await account.findByRole("alert")).getAttribute("data-error")).toBe("outdated_load_failed");
  expect(account.queryByRole("button", { name: "Disconnect" })).toBeNull();
  expect(account.getByRole("time").getAttribute("datetime")).toBe("2025-01-01T12:00:00.000Z");
  api.route(read, { body: empty });
  await user.click(account.getByRole("button", { name: /retry/i }));
  expect(await account.findByText("Not connected")).toBeTruthy();
});

test("a successful test cannot certify the replacement returned by a refresh", async () => {
  const { account, api, user } = await open({ body: connected });
  const check = await account.findByRole("button", { name: "Test connection" });
  api.route(`POST ${path}/test`, { status: 204 });
  api.route(read, { body: { ...connected, revision: "replaced" } });
  await user.click(check);
  expect((await account.findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect(account.queryByText(/passed/i)).toBeNull();
  expect(account.getByText("Connected")).toBeTruthy();
});

test("a throttled account read offers retry without claiming the integration is disabled", async () => {
  const { account } = await open({ status: 429 });
  expect((await account.findByRole("alert")).getAttribute("data-error")).toBe("limited");
  expect(account.queryAllByText(/not available/i)).toHaveLength(0);
  expect(account.getByRole("button", { name: /retry/i })).toBeTruthy();
});

test.each([
  ["failed", /could not connect/i],
  ["limited", /request limit.*later/i],
  ["cancelled", /cancelled/i],
  ["stale", /connection changed/i],
] as const)("a %s return explains the outcome without replacing the saved account", async (outcome, message) => {
  window.history.replaceState(null, "", `/settings?category=projects&community=${outcome}#community-accounts`);
  const { account, api } = await open({ body: connected });
  expect(await account.findByText("Connected")).toBeTruthy();
  expect(account.getByText(message)).toBeTruthy();
  expect(account.getByRole("alert").getAttribute("data-error")).toBe(outcome);
  expect(window.location.search + window.location.hash).toBe("?category=general#connected-accounts");
  expect(document.activeElement).toBe(account.getByText("MyMiniFactory"));
  expect(api.navigations()).toEqual([]);
});

test.each(["connected", "constructor", "private-detail", "failed&community=limited"])(
  "a return with community=%s cannot certify an account or show untrusted details",
  async (value) => {
    window.history.replaceState(null, "", `/settings?category=projects&community=${value}#community-accounts`);
    const { account } = await open({ body: empty });
    expect(await account.findByText("Not connected")).toBeTruthy();
    expect(account.queryByText(/^(connected|verified)$|private-detail/i)).toBeNull();
    expect(account.queryByRole("alert")).toBeNull();
  },
);
