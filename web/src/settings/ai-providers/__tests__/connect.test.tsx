import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen } from "../../../__tests__/as-admin";
import { AiProviders } from "../section";
import { anthropic, key, ollama, path, providersApi } from "./fixtures";

async function choose(kind: string) {
  const user = userEvent.setup();
  render(<AiProviders />);
  await user.click(await screen.findByRole("button", { name: "Add a provider" }));
  await user.click(screen.getByRole("button", { name: (label) => label === kind || label.startsWith(`${kind} `) }));
  return user;
}

test("an empty list says no provider is connected", async () => {
  providersApi();
  render(<AiProviders />);
  expect(await screen.findByText(/No AI provider is connected/)).toBeTruthy();
  expect(screen.queryByRole("list", { name: "Connected providers" })).toBeNull();
});

test("a server with no settings key says so", async () => {
  providersApi([], false);
  render(<AiProviders />);
  expect((await screen.findByText(/no settings key/)).getAttribute("data-warning")).toBe("no_settings_key");
});

test("connecting a native provider sends only its kind and key, and shows the provider once checked", async () => {
  const api = providersApi();
  api.route(`POST ${path}`, { status: 201, body: anthropic });
  const user = await choose("Anthropic");
  await user.type(screen.getByLabelText("API key"), key);
  await user.click(screen.getByRole("button", { name: "Connect" }));

  expect((await screen.findByRole("status")).textContent).toBe("Saved after a successful check");
  expect(api.sent("POST", path).map(({ body }) => body)).toEqual([{ kind: "anthropic", key }]);
  expect(document.body.textContent).not.toContain(key);
  await user.click(screen.getByRole("button", { name: "Done" }));
  expect(screen.getByRole("button", { name: /^Anthropic/ }).getAttribute("data-saved")).toBe("key");
});

test("a refused key keeps the form, says nothing was saved, and never shows the key", async () => {
  const api = providersApi();
  const refused = "The provider refused this key. Check the key and enter it again.";
  api.route(`POST ${path}`, { status: 502, body: { code: "key_refused", error: refused } });
  const user = await choose("OpenAI");
  await user.type(screen.getByLabelText("API key"), key);
  await user.click(screen.getByRole("button", { name: "Connect" }));

  expect((await screen.findByRole("alert")).textContent).toBe(`${refused} Nothing was saved.`);
  expect(screen.getByLabelText("API key")).toBeTruthy();
  expect(document.body.textContent).not.toContain(key);
});

test("changing what was refused clears the refusal", async () => {
  const api = providersApi();
  api.route(`POST ${path}`, { status: 422, body: { error: "Enter the API key." } });
  const user = await choose("OpenAI-compatible");
  await user.click(screen.getByRole("button", { name: "Connect" }));
  await screen.findByRole("alert");
  await user.click(screen.getByRole("button", { name: /^Ollama/ }));
  expect(screen.queryByRole("alert")).toBeNull();

  await user.click(screen.getByRole("button", { name: "Connect" }));
  await screen.findByRole("alert");
  await user.type(screen.getByLabelText("Address"), "x");
  expect(screen.queryByRole("alert")).toBeNull();

  await user.click(screen.getByRole("button", { name: "Connect" }));
  await screen.findByRole("alert");
  await user.type(screen.getByLabelText("API key (optional)"), "x");
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a dropped network says what failed without claiming the server answered", async () => {
  const api = providersApi();
  api.route(`POST ${path}`, () => Promise.reject(new TypeError("dropped")));
  const user = await choose("Google Gemini");
  await user.type(screen.getByLabelText("API key"), key);
  await user.click(screen.getByRole("button", { name: "Connect" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("unreachable");
});

test("a host on the network is connected only after it is allowed, with the host confirmed", async () => {
  const api = providersApi();
  api.route(`POST ${path}`, ({ body }) =>
    (body as { confirmed_host?: string }).confirmed_host
      ? { status: 201, body: ollama }
      : { status: 409, body: { code: "confirm_host", error: "Confirm this host." } },
  );
  const user = await choose("OpenAI-compatible");
  await user.click(screen.getByRole("button", { name: /^Ollama/ }));
  await user.click(screen.getByRole("button", { name: "Connect" }));

  await screen.findByRole("heading", { name: "Allow this address?" });
  expect(screen.getByText(ollama.address as string)).toBeTruthy();
  expect(screen.getByText("Shared local service · everyone in the workshop can use it")).toBeTruthy();
  expect(screen.getByText(/Confirming adds this as a shared local service/)).toBeTruthy();
  expect(screen.getByText(/Only an Admin can add or remove it/)).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Confirm host & connect" }));

  await screen.findByText("Saved after a successful check");
  expect(api.sent("POST", path).map(({ body }) => body)).toEqual([
    { kind: "openai_compatible", address: ollama.address },
    { kind: "openai_compatible", address: ollama.address, confirmed_host: "ollama:11434" },
  ]);
});

test("an allowed host shows the check in progress, which can be stopped", async () => {
  const api = providersApi();
  api.route(`POST ${path}`, ({ body }) =>
    (body as { confirmed_host?: string }).confirmed_host
      ? new Promise(() => {})
      : { status: 409, body: { code: "confirm_host", error: "Confirm this host." } },
  );
  const user = await choose("OpenAI-compatible");
  await user.click(screen.getByRole("button", { name: /^Ollama/ }));
  await user.click(screen.getByRole("button", { name: "Connect" }));
  await user.click(await screen.findByRole("button", { name: "Confirm host & connect" }));

  expect((await screen.findByRole("status")).getAttribute("data-state")).toBe("checking_new");
  expect(screen.queryByRole("button", { name: "Confirm host & connect" })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(await screen.findByRole("button", { name: "Add a provider" })).toBeTruthy();
});

test("cancelling a host confirmation returns to the form with the address kept", async () => {
  const api = providersApi();
  api.route(`POST ${path}`, { status: 409, body: { code: "confirm_host", error: "Confirm this host." } });
  const user = await choose("OpenAI-compatible");
  await user.type(screen.getByLabelText("Address"), "http://studio.local:1234/v1");
  await user.click(screen.getByRole("button", { name: "Connect" }));
  await user.click(await screen.findByRole("button", { name: "Cancel" }));
  expect((screen.getByLabelText("Address") as HTMLInputElement).value).toBe("http://studio.local:1234/v1");
});

test("cancelling a check stops waiting and reads the list again", async () => {
  const api = providersApi();
  api.route(`POST ${path}`, () => new Promise(() => {}));
  const user = await choose("Anthropic");
  await user.type(screen.getByLabelText("API key"), key);
  await user.click(screen.getByRole("button", { name: "Connect" }));
  expect((await screen.findByRole("status")).getAttribute("data-state")).toBe("checking_new");

  api.route(`GET ${path}`, { body: { providers: [anthropic], keeps_keys: true } });
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect((await screen.findByRole("button", { name: /^Anthropic/ })).getAttribute("data-saved")).toBe("key");
});

test("change provider goes back to the kinds, and cancel to the list", async () => {
  providersApi();
  const user = await choose("Anthropic");
  await user.click(screen.getByRole("button", { name: "Change provider" }));
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByRole("button", { name: "Add a provider" })).toBeTruthy();
});

test("a failed read can be retried", async () => {
  const api = providersApi();
  api.route(`GET ${path}`, { status: 500 });
  const user = userEvent.setup();
  render(<AiProviders />);
  expect((await screen.findByRole("alert")).textContent).toBe("Could not read the AI providers.");
  api.route(`GET ${path}`, { body: { providers: [anthropic], keeps_keys: true } });
  await user.click(screen.getByRole("button", { name: "Retry" }));
  expect(await screen.findByRole("button", { name: /^Anthropic/ })).toBeTruthy();
});

test("xAI connects with a key, like the other native providers", async () => {
  const xai = { ...anthropic, id: "8f0c7c56-0f47-4c3a-9f61-3a3f7f4fd003", kind: "xai" as const };
  const api = providersApi();
  api.route(`POST ${path}`, { status: 201, body: xai });
  const user = await choose("xAI");
  await user.type(screen.getByLabelText("API key"), key);
  await user.click(screen.getByRole("button", { name: "Connect" }));
  expect(await screen.findByRole("heading", { name: "xAI" })).toBeTruthy();
  expect(api.sent("POST", path).map(({ body }) => body)).toEqual([{ kind: "xai", key }]);
});

test("a host on the network confirmed with a key stays private to the profile", async () => {
  const api = providersApi();
  api.route(`POST ${path}`, { status: 409, body: { code: "confirm_host", error: "Confirm this host." } });
  const user = await choose("OpenAI-compatible");
  expect(screen.getByText(/A local service with no key is shared with the workshop/)).toBeTruthy();
  expect(screen.getByText("Your profile · or the workshop’s, for a local service with no key")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: /^Ollama/ }));
  await user.type(screen.getByLabelText("API key (optional)"), key);
  await user.click(screen.getByRole("button", { name: "Connect" }));

  await screen.findByRole("heading", { name: "Allow this address?" });
  expect(screen.getByText("Your profile · only you can use it")).toBeTruthy();
  expect(screen.queryByText(/Confirming adds this as a shared local service/)).toBeNull();
});

test("choosing a provider says connections are the person's own", async () => {
  providersApi();
  await choose("Anthropic");
  await userEvent.setup().click(screen.getByRole("button", { name: "Change provider" }));
  expect(screen.getByText("Add a provider / Your profile")).toBeTruthy();
  expect(screen.getByText("Your profile · only you can use it")).toBeTruthy();
});
