import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, waitFor, within } from "../../__tests__/as-admin";
import { nth } from "../../__tests__/items";
import { Settings } from "../settings";
import { connectionPath, homeAssistantApi, revision, testPath, token, url } from "./home-assistant-fixtures";

const httpUrl = "http://home-assistant.example:8123";
const replacementUrl = "https://replacement-home-assistant.example";
const replacementRevision = "2f0848f7-fd74-4a13-ba7f-b9dbb6d4befe";
const unencryptedToken = /Home Assistant.*token.*unencrypted/i;
const changedConnection = "The saved Home Assistant connection changed. Reload settings and try again.";
const changedResponse = {
  status: 409,
  body: { error: changedConnection, code: "home_assistant_connection_changed" },
};
const checkedAt = "2026-12-19T15:00:00Z";
const connected = { state: "connected", checked_at: checkedAt };

const editButton = () => screen.findByRole("button", { name: "Edit connection" });
const saveButton = () => screen.getByRole("button", { name: "Test and save" });
const urlField = () => screen.findByLabelText("Home Assistant URL") as Promise<HTMLInputElement>;
const tokenField = () => screen.getByLabelText(/access token/i) as HTMLInputElement;
const removeButton = () => screen.getByRole("button", { name: "Remove connection" });

function openSettings() {
  const user = userEvent.setup();
  return { user, ...render(<Settings />) };
}

test("first setup saves the credentials through one tested write and focuses the summary heading", async () => {
  const api = homeAssistantApi();
  api.route(`PUT ${connectionPath}`, { body: { url, token_saved: true, revision, status: connected } });
  const { user } = openSettings();
  await user.type(await urlField(), url);
  expect(tokenField().type).toBe("password");
  await user.type(tokenField(), token);
  expect(screen.queryByRole("button", { name: "Add sensor" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Test connection" })).toBeNull();

  await user.click(saveButton());
  expect(await screen.findByRole("button", { name: "Add sensor" })).toBeTruthy();
  const heading = screen.getByRole("heading", { name: "Home Assistant", description: /Status Connected/ });
  expect(document.activeElement).toBe(heading);
  expect(screen.getByText("Connected")).toBeTruthy();
  expect(screen.queryByLabelText(/access token/i)).toBeNull();
  expect(screen.queryByText(token)).toBeNull();
  expect(nth(api.sent("PUT", connectionPath), 0).body).toEqual({ url, token });
  expect(api.sent("POST", testPath)).toEqual([]);
});

test("a saved HTTP address stays hidden while connected but warns in the editor", async () => {
  homeAssistantApi(httpUrl);
  const { user } = openSettings();
  const edit = await editButton();
  expect(screen.getByText("Connected")).toBeTruthy();
  expect(screen.queryByText(httpUrl)).toBeNull();
  expect(screen.queryByLabelText("Home Assistant URL")).toBeNull();
  expect(screen.queryByLabelText(/access token/i)).toBeNull();
  expect(screen.queryByText(unencryptedToken)).toBeNull();

  await user.click(edit);
  const field = await urlField();
  expect(field.value).toBe(httpUrl);
  expect(document.activeElement).toBe(field);
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("unencrypted_http");
  await user.type(field, "?invalid");
  expect(screen.queryByText(unencryptedToken)).toBeNull();
});

test("Replace opens an empty token field and Keep discards the replacement", async () => {
  const api = homeAssistantApi(url);
  api.route(`PUT ${connectionPath}`, { body: { url, token_saved: true, revision, status: connected } });
  const { user } = openSettings();
  await user.click(await editButton());
  expect(screen.getByText("Saved token will be kept")).toBeTruthy();
  expect(screen.queryByLabelText(/access token/i)).toBeNull();

  await user.click(screen.getByRole("button", { name: "Replace token" }));
  expect(tokenField().value).toBe("");
  await user.type(tokenField(), token);
  await user.click(screen.getByRole("button", { name: "Keep saved token" }));
  expect(screen.queryByLabelText(/access token/i)).toBeNull();
  await user.click(screen.getByRole("button", { name: "Replace token" }));
  expect(tokenField().value).toBe("");
  await user.click(screen.getByRole("button", { name: "Keep saved token" }));
  await user.type(await urlField(), "/");
  await user.click(saveButton());
  expect(await screen.findByText("Connected")).toBeTruthy();
  expect(nth(api.sent("PUT", connectionPath), 0).body).toEqual({ url });
});

test("a changed URL requires a new token instead of reusing the saved one", async () => {
  const api = homeAssistantApi(url);
  api.route(`PUT ${connectionPath}`, {
    body: { url: replacementUrl, token_saved: true, revision: replacementRevision, status: connected },
  });
  const { user } = openSettings();
  await user.click(await editButton());
  const address = await urlField();
  await user.clear(address);
  await user.type(address, replacementUrl);
  await user.click(saveButton());
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("token_missing");
  expect(api.sent("PUT", connectionPath)).toEqual([]);

  await user.type(tokenField(), token);
  await user.click(saveButton());
  expect(await screen.findByText("Connected")).toBeTruthy();
  expect(nth(api.sent("PUT", connectionPath), 0).body).toEqual({ url: replacementUrl, token });
});

test("a failed edit leaves the old connection and sensor setup usable without echoing the draft token", async () => {
  const api = homeAssistantApi(url);
  api.route(`PUT ${connectionPath}`, { status: 422, body: { error: `Token ${token} was refused.` } });
  const { user } = openSettings();
  await user.click(await editButton());
  const address = await urlField();
  await user.clear(address);
  await user.type(address, replacementUrl);
  await user.type(tokenField(), token);
  await user.click(saveButton());
  const refusal = await screen.findByRole("alert");
  expect(refusal.getAttribute("data-error")).toBe("save_failed");
  expect(refusal.textContent).toBe("Token [redacted] was refused.");
  expect(screen.queryByText(new RegExp(token))).toBeNull();
  expect(address.value).toBe(replacementUrl);

  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(await screen.findByText("Connected")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Add sensor" })).toBeTruthy();
  await user.click(await editButton());
  expect((await urlField()).value).toBe(url);
  expect(screen.queryByLabelText(/access token/i)).toBeNull();
});

test("a saved test waits for a fresh public snapshot and sends only the saved URL", async () => {
  const api = homeAssistantApi(url);
  let finishTest = () => {};
  const testReply = new Promise<{ status: number }>((resolve) => {
    finishTest = () => resolve({ status: 204 });
  });
  api.route(`POST ${testPath}`, () => testReply);
  const { user } = openSettings();
  await user.click(await screen.findByRole("button", { name: "Test connection" }));
  expect(await screen.findByText(/checking/i)).toBeTruthy();
  expect(((await editButton()) as HTMLButtonElement).disabled).toBe(true);
  expect(screen.queryByLabelText("Home Assistant URL")).toBeNull();
  expect(nth(api.sent("POST", testPath), 0).body).toEqual({ url });

  api.route(`GET ${connectionPath}`, {
    body: {
      url,
      token_saved: true,
      revision,
      status: { state: "not_connected", checked_at: checkedAt, reason: "Token refused." },
    },
  });
  finishTest();
  expect(await screen.findByText("Not connected")).toBeTruthy();
  expect(screen.getByText(/token refused/i)).toBeTruthy();
  expect(screen.getByText(url)).toBeTruthy();
  expect(screen.getByText(/saved · never shown again/i)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Add sensor" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Try now" })).toBeNull();
  expect(((await editButton()) as HTMLButtonElement).disabled).toBe(false);
});

test("a non-204 saved test result reports its failure even if settings can still be read", async () => {
  const api = homeAssistantApi(url);
  api.route(`POST ${testPath}`, { status: 200, body: { unexpected: true } });
  const { user } = openSettings();
  await user.click(await screen.findByRole("button", { name: "Test connection" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("test_failed");
  expect(screen.queryByText("Connection test passed.")).toBeNull();
});

test("Try now recovers a disconnected saved connection without editing its credentials", async () => {
  const api = homeAssistantApi(url);
  api.route(`GET ${connectionPath}`, {
    body: {
      url,
      token_saved: true,
      revision,
      status: { state: "disconnected", disconnected_at: checkedAt, reason: "Home Assistant stopped answering." },
    },
  });
  const { user } = openSettings();
  const retry = await screen.findByRole("button", { name: "Try now" });
  expect(screen.getByText("Disconnected")).toBeTruthy();
  expect(screen.getByText(/Home Assistant stopped answering/i)).toBeTruthy();
  expect(screen.getByText(/trying again/i)).toBeTruthy();
  expect(screen.getByText(url)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Add sensor" })).toBeNull();

  api.route(`POST ${testPath}`, () => {
    api.route(`GET ${connectionPath}`, { body: { url, token_saved: true, revision, status: connected } });
    return { status: 204 };
  });
  await user.click(retry);
  expect(await screen.findByText("Connected")).toBeTruthy();
  expect(screen.queryByText(url)).toBeNull();
  expect(nth(api.sent("POST", testPath), 0).body).toEqual({ url });
});

test("a mounted saved card picks up status changes using only public settings reads", async () => {
  const api = homeAssistantApi(url);
  openSettings();
  await screen.findByText("Connected");
  api.route(`GET ${connectionPath}`, {
    body: {
      url,
      token_saved: true,
      revision,
      status: { state: "not_connected", checked_at: checkedAt, reason: "Token expired." },
    },
  });
  expect(await screen.findByText("Not connected", {}, { timeout: 12_000 })).toBeTruthy();
  expect(screen.getByText(/token expired/i)).toBeTruthy();
  expect(api.sent("POST", testPath)).toEqual([]);
  expect(api.sent("GET", `${connectionPath}/devices`)).toEqual([]);
}, 13_000);

test("Remove needs confirmation, reports a binding refusal, and returns to setup after a 204", async () => {
  const api = homeAssistantApi(url);
  const { user } = openSettings();
  await editButton();
  await user.click(removeButton());
  const confirmation = () => within(screen.getByRole("alertdialog", { name: "Remove connection?" }));
  await user.click(confirmation().getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(api.sent("DELETE", connectionPath)).toEqual([]);

  api.route(`DELETE ${connectionPath}`, {
    status: 409,
    body: { error: "Unlink Home Assistant sensors before removing the connection." },
  });
  await user.click(removeButton());
  await user.click(confirmation().getByRole("button", { name: "Remove connection" }));
  expect((await confirmation().findByRole("alert")).textContent).toBe(
    "Unlink Home Assistant sensors before removing the connection.",
  );
  expect(screen.getByText("Connected")).toBeTruthy();

  api.route(`DELETE ${connectionPath}`, () => {
    api.route(`GET ${connectionPath}`, { body: { url: null, token_saved: false } });
    return { status: 204 };
  });
  const readsBeforeRemove = api.sent("GET", connectionPath).length;
  await user.click(confirmation().getByRole("button", { name: "Remove connection" }));
  expect((await urlField()).value).toBe("");
  expect(tokenField().value).toBe("");
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(screen.queryByRole("region", { name: "Sensors" })).toBeNull();
  expect(api.sent("GET", connectionPath).length).toBeGreaterThan(readsBeforeRemove);
});

test("an open removal confirmation keeps its revision across a poll and requires a new confirmation after conflict", async () => {
  const api = homeAssistantApi(url);
  const { user } = openSettings();
  await editButton();
  await user.click(removeButton());
  const confirm = () =>
    within(screen.getByRole("alertdialog", { name: "Remove connection?" })).getByRole("button", {
      name: "Remove connection",
    });
  const replacement = { url, token_saved: true, revision: replacementRevision };
  api.route(`GET ${connectionPath}`, {
    body: { ...replacement, status: { state: "not_connected", checked_at: checkedAt, reason: "Check failed." } },
  });
  await screen.findByText("Not connected", {}, { timeout: 12_000 });
  api.route(`DELETE ${connectionPath}`, ({ query }) => {
    if (query === `?revision=${replacementRevision}`) {
      api.route(`GET ${connectionPath}`, { body: { url: null, token_saved: false } });
      return { status: 204 };
    }
    api.route(`GET ${connectionPath}`, { body: { ...replacement, status: connected } });
    return changedResponse;
  });

  await user.click(confirm());
  expect(api.sent("DELETE", connectionPath)[0]?.query).toBe(`?revision=${revision}`);
  expect((await screen.findByRole("alert")).textContent).toBe(changedConnection);
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(screen.getByText("Connected")).toBeTruthy();

  await user.click(removeButton());
  await user.click(confirm());
  expect((await urlField()).value).toBe("");
}, 13_000);

test("a concurrent saved test refreshes to the new destination and preserves the server's unchecked state", async () => {
  const api = homeAssistantApi(url);
  api.route(`POST ${testPath}`, changedResponse);
  const { user } = openSettings();
  const testConnection = await screen.findByRole("button", { name: "Test connection" });
  api.route(`GET ${connectionPath}`, {
    body: { url: replacementUrl, token_saved: true, revision: replacementRevision },
  });
  await user.click(testConnection);
  expect((await screen.findByRole("alert")).textContent).toBe(changedConnection);
  expect(screen.queryByText("Connected")).toBeNull();
  await user.click(await editButton());
  expect((await urlField()).value).toBe(replacementUrl);
});

test("a stale tokenless save refreshes the saved connection without dropping draft edits", async () => {
  const api = homeAssistantApi(url);
  api.route(`PUT ${connectionPath}`, changedResponse);
  const { user } = openSettings();
  await user.click(await editButton());
  const address = await urlField();
  await user.type(address, "/");

  api.route(`GET ${connectionPath}`, {
    body: {
      url: replacementUrl,
      token_saved: true,
      revision: replacementRevision,
      status: { state: "not_connected", reason: "Token rejected." },
    },
  });
  await user.click(saveButton());
  expect((await screen.findByRole("alert")).textContent).toBe(changedConnection);
  expect(address.value).toBe(`${url}/`);
  expect(tokenField().value).toBe("");

  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByText(replacementUrl)).toBeTruthy();
});

test("a failed settings read can be retried without assuming no connection exists", async () => {
  const api = homeAssistantApi(url);
  api.route(`GET ${connectionPath}`, { status: 500 });
  const { user } = openSettings();
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("read_failed");
  expect(screen.queryByLabelText("Home Assistant URL")).toBeNull();
  api.route(`GET ${connectionPath}`, { body: { url, token_saved: true, revision } });
  await user.click(screen.getByRole("button", { name: "Retry" }));
  expect(await screen.findByRole("button", { name: "Test connection" })).toBeTruthy();
  expect(screen.queryByText("Connected")).toBeNull();
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
});
