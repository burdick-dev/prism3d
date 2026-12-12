import { expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Settings } from "../settings";
import { connectionPath, homeAssistantApi, testPath, token, url } from "./home-assistant-fixtures";

const httpUrl = "http://home-assistant.example:8123";
const unencryptedToken = /Home Assistant.*token.*unencrypted/i;
const changedConnection = "The saved Home Assistant connection changed. Reload settings and try again.";
const changedResponse = {
  status: 409,
  body: { error: changedConnection, code: "home_assistant_connection_changed" },
};
const replacementUrl = "https://replacement-home-assistant.example";

async function configure() {
  const user = userEvent.setup();
  render(<Settings />);
  await user.click(await screen.findByRole("button", { name: "Connect Home Assistant" }));
  return user;
}

test("a valid HTTP draft warns about the unencrypted token before testing or saving", async () => {
  homeAssistantApi();
  const user = await configure();
  const address = screen.getByLabelText("Home Assistant URL");

  await user.type(address, "HTTP://");
  expect(screen.queryByText(unencryptedToken)).toBeNull();
  await user.type(address, "home-assistant.example:8123/");
  expect(screen.getByText(unencryptedToken).textContent).toMatch(/HTTPS.*untrusted networks/i);

  await user.type(address, "?invalid");
  expect(screen.queryByText(unencryptedToken)).toBeNull();
  await user.clear(address);
  await user.type(address, url);
  expect(screen.queryByText(unencryptedToken)).toBeNull();
});

test("a saved HTTP connection warns without blocking testing or saving", async () => {
  const api = homeAssistantApi(httpUrl);
  api.route(`POST ${testPath}`, { status: 204 });
  api.route(`PUT ${connectionPath}`, { body: { url: httpUrl, token_saved: true } });
  const user = userEvent.setup();
  render(<Settings />);

  const testConnection = await screen.findByRole("button", { name: "Test connection" });
  expect(screen.getByText(unencryptedToken).textContent).toMatch(/HTTPS.*untrusted networks/i);
  await user.click(testConnection);
  await screen.findByText("Connection test passed.");

  await user.click(screen.getByRole("button", { name: "Edit connection" }));
  await user.click(screen.getByRole("button", { name: "Save connection" }));
  await screen.findByText("Connection saved.");
  expect(screen.getByText(unencryptedToken)).toBeTruthy();
});

test("a tested draft does not unlock sensor setup until the connection is saved", async () => {
  const api = homeAssistantApi();
  api.route(`POST ${testPath}`, { status: 204 });
  api.route(`PUT ${connectionPath}`, { body: { url, token_saved: true } });
  const user = await configure();
  expect(screen.queryByRole("button", { name: "Add sensor" })).toBeNull();

  await user.type(screen.getByLabelText("Home Assistant URL"), url);
  const password = screen.getByLabelText("Access token") as HTMLInputElement;
  expect(password.type).toBe("password");
  await user.type(password, token);
  await user.click(screen.getByRole("button", { name: "Test connection" }));
  await screen.findByText(/not saved yet/i);
  expect(api.sent("POST", testPath)[0].body).toEqual({ url, token });
  expect(screen.queryByRole("button", { name: "Add sensor" })).toBeNull();

  await user.click(screen.getByRole("button", { name: "Save connection" }));
  expect(await screen.findByRole("button", { name: "Add sensor" })).toBeTruthy();
  expect(api.sent("PUT", connectionPath)[0].body).toEqual({ url, token });
  expect(screen.queryByText(token)).toBeNull();
  await user.click(screen.getByRole("button", { name: "Edit connection" }));
  expect((screen.getByLabelText("Access token") as HTMLInputElement).value).toBe("");
});

test("a saved connection can be tested without sending or showing the stored token", async () => {
  const api = homeAssistantApi(url);
  api.route(`GET ${connectionPath}`, { body: { url, token_saved: true, token } });
  api.route(`POST ${testPath}`, { status: 204 });
  const user = userEvent.setup();
  render(<Settings />);

  expect(await screen.findByRole("button", { name: "Add sensor" })).toBeTruthy();
  expect(screen.getByText("Connection saved")).toBeTruthy();
  expect(screen.queryByText(unencryptedToken)).toBeNull();
  await user.click(await screen.findByRole("button", { name: "Test connection" }));
  await screen.findByText("Connection test passed.");
  expect(screen.getByText("Connected")).toBeTruthy();
  expect(api.sent("POST", testPath)[0].body).toEqual({ url });
  expect(screen.queryByText(token)).toBeNull();

  api.route(`POST ${testPath}`, { status: 502, body: { error: "Home Assistant did not answer." } });
  await user.click(screen.getByRole("button", { name: "Test connection" }));
  expect((await screen.findByRole("alert")).textContent).toBe("Home Assistant did not answer.");
  expect(screen.queryByRole("button", { name: "Add sensor" })).toBeNull();
});

test("a non-204 reply does not report an apparently successful test", async () => {
  const api = homeAssistantApi(url);
  api.route(`POST ${testPath}`, { status: 200, body: { unexpected: true } });
  const user = userEvent.setup();
  render(<Settings />);
  await user.click(await screen.findByRole("button", { name: "Test connection" }));
  expect((await screen.findByRole("alert")).textContent).toMatch(/could not test/i);
  expect(screen.queryByText("Connection test passed.")).toBeNull();
});

test("a stale saved test refreshes the address and blocks adding sensors until it passes at the new address", async () => {
  const api = homeAssistantApi(url);
  const user = userEvent.setup();
  render(<Settings />);
  const testConnection = await screen.findByRole("button", { name: "Test connection" });
  expect(screen.getByRole("button", { name: "Add sensor" })).toBeTruthy();

  api.route(`POST ${testPath}`, changedResponse);
  api.route(`GET ${connectionPath}`, { body: { url: replacementUrl, token_saved: true } });
  await user.click(testConnection);

  expect(await screen.findByText(replacementUrl)).toBeTruthy();
  expect(screen.queryByText(url)).toBeNull();
  expect(screen.getByRole("alert").textContent).toBe(changedConnection);
  expect(screen.queryByRole("button", { name: "Add sensor" })).toBeNull();

  api.route(`POST ${testPath}`, ({ body }) =>
    (body as { url: string }).url === replacementUrl ? { status: 204 } : { status: 422 },
  );
  await user.click(testConnection);
  expect(await screen.findByRole("button", { name: "Add sensor" })).toBeTruthy();
  expect(screen.getByText("Connected")).toBeTruthy();
});

test("a stale tokenless save refreshes the saved connection without dropping draft edits", async () => {
  const api = homeAssistantApi(url);
  const user = userEvent.setup();
  render(<Settings />);
  await user.click(await screen.findByRole("button", { name: "Edit connection" }));
  const address = screen.getByLabelText("Home Assistant URL") as HTMLInputElement;
  await user.type(address, "/");

  api.route(`PUT ${connectionPath}`, changedResponse);
  api.route(`GET ${connectionPath}`, { body: { url: replacementUrl, token_saved: true } });
  await user.click(screen.getByRole("button", { name: "Save connection" }));
  expect((await screen.findByRole("alert")).textContent).toBe(changedConnection);
  expect(address.value).toBe(`${url}/`);
  expect(screen.getByText(/enter a long-lived access token/i)).toBeTruthy();

  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByText(replacementUrl)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Add sensor" })).toBeNull();
});

test("sensor setup stays blocked if refreshing settings after a conflict fails", async () => {
  const api = homeAssistantApi(url);
  const user = userEvent.setup();
  render(<Settings />);
  const testConnection = await screen.findByRole("button", { name: "Test connection" });
  api.route(`POST ${testPath}`, changedResponse);
  api.route(`GET ${connectionPath}`, { status: 500 });
  await user.click(testConnection);

  expect((await screen.findByRole("alert")).textContent).toMatch(/could not read the Home Assistant settings/i);
  expect(screen.queryByRole("button", { name: "Add sensor" })).toBeNull();
});

test("a conflict saving an explicit new address does not invalidate the saved connection", async () => {
  const api = homeAssistantApi(url);
  const user = userEvent.setup();
  render(<Settings />);
  await user.click(await screen.findByRole("button", { name: "Edit connection" }));
  const address = screen.getByLabelText("Home Assistant URL") as HTMLInputElement;
  await user.clear(address);
  await user.type(address, replacementUrl);
  const password = screen.getByLabelText("Access token") as HTMLInputElement;
  await user.type(password, token);

  const bound = "Remove printer power bindings before changing the Home Assistant address.";
  api.route(`PUT ${connectionPath}`, { status: 409, body: { error: bound } });
  await user.click(screen.getByRole("button", { name: "Save connection" }));
  expect((await screen.findByRole("alert")).textContent).toBe(bound);
  expect(address.value).toBe(replacementUrl);
  expect(password.value).toBe(token);
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByText(url)).toBeTruthy();
  expect(screen.getByRole("button", { name: "Add sensor" })).toBeTruthy();
});

test("a concurrent explicit save refreshes the current connection without clearing the draft", async () => {
  const api = homeAssistantApi(url);
  const user = userEvent.setup();
  render(<Settings />);
  await user.click(await screen.findByRole("button", { name: "Edit connection" }));
  const password = screen.getByLabelText("Access token") as HTMLInputElement;
  await user.type(password, token);
  api.route(`PUT ${connectionPath}`, changedResponse);
  api.route(`GET ${connectionPath}`, { body: { url: replacementUrl, token_saved: true } });

  await user.click(screen.getByRole("button", { name: "Save connection" }));
  expect((await screen.findByRole("alert")).textContent).toBe(changedConnection);
  expect(password.value).toBe(token);
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByText(replacementUrl)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Add sensor" })).toBeNull();
});

test("a trailing slash on the saved URL does not require a new token", async () => {
  const api = homeAssistantApi(url);
  api.route(`PUT ${connectionPath}`, { body: { url, token_saved: true } });
  const user = userEvent.setup();
  render(<Settings />);
  await user.click(await screen.findByRole("button", { name: "Edit connection" }));
  await user.type(screen.getByLabelText("Home Assistant URL"), "/");
  await user.click(screen.getByRole("button", { name: "Save connection" }));
  await screen.findByText("Connection saved.");
  expect(api.sent("PUT", connectionPath)[0].body).toEqual({ url });
});

test("a changed URL requires a new token instead of reusing the saved one", async () => {
  const api = homeAssistantApi(url);
  const newUrl = "https://other-home-assistant.example";
  api.route(`PUT ${connectionPath}`, { body: { url: newUrl, token_saved: true } });
  const user = userEvent.setup();
  render(<Settings />);
  await user.click(await screen.findByRole("button", { name: "Edit connection" }));
  const address = screen.getByLabelText("Home Assistant URL");
  await user.clear(address);
  await user.type(address, newUrl);
  await user.click(screen.getByRole("button", { name: "Save connection" }));
  expect((await screen.findByRole("alert")).textContent).toMatch(/enter.*access token/i);
  expect(api.sent("PUT", connectionPath)).toEqual([]);
  await user.type(screen.getByLabelText("Access token"), token);
  expect(screen.queryByRole("alert")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Save connection" }));
  expect(await screen.findByRole("button", { name: "Add sensor" })).toBeTruthy();
  expect(api.sent("PUT", connectionPath)[0].body).toEqual({ url: newUrl, token });
});

test("a refused save keeps the form open and never echoes a draft token", async () => {
  const api = homeAssistantApi();
  api.route(`PUT ${connectionPath}`, { status: 422, body: { error: `Token ${token} was refused.` } });
  const user = await configure();
  await user.type(screen.getByLabelText("Home Assistant URL"), url);
  await user.type(screen.getByLabelText("Access token"), token);
  await user.click(screen.getByRole("button", { name: "Save connection" }));
  expect((await screen.findByRole("alert")).textContent).toMatch(/was refused/i);
  expect(screen.queryByText(new RegExp(token))).toBeNull();
  expect(screen.queryByRole("button", { name: "Add sensor" })).toBeNull();

  await user.click(screen.getByRole("button", { name: "Cancel" }));
  await user.click(screen.getByRole("button", { name: "Connect Home Assistant" }));
  expect((screen.getByLabelText("Access token") as HTMLInputElement).value).toBe("");
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a failed settings read can be retried without assuming no connection exists", async () => {
  const api = homeAssistantApi(url);
  api.route(`GET ${connectionPath}`, { status: 500 });
  const user = userEvent.setup();
  render(<Settings />);
  expect((await screen.findByRole("alert")).textContent).toMatch(/could not read/i);
  expect(screen.queryByRole("button", { name: "Connect Home Assistant" })).toBeNull();
  api.route(`GET ${connectionPath}`, { body: { url, token_saved: true } });
  await user.click(screen.getByRole("button", { name: "Retry" }));
  expect(await screen.findByRole("button", { name: "Test connection" })).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
});
