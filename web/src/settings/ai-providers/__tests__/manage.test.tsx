import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, waitFor, within } from "../../../__tests__/as-admin";
import { render as member } from "../../../__tests__/as-member";
import { nth } from "../../../__tests__/items";
import { AiProviders } from "../section";
import { anthropic, key, ollama, path, providersApi, router } from "./fixtures";

async function open(name: RegExp) {
  const user = userEvent.setup();
  render(<AiProviders />);
  await user.click(await screen.findByRole("button", { name }));
  return user;
}

test("a saved provider shows whether a key is kept, never the key, and no check it did not just pass", async () => {
  providersApi([anthropic]);
  await open(/^Anthropic/);
  expect(screen.getByText("Key saved · not shown again")).toBeTruthy();
  expect(screen.queryByText("Saved after a successful check")).toBeNull();
  expect(screen.getByText("Your profile · only you can use it")).toBeTruthy();
  expect(screen.getByText(/connects the provider for you only.*Removing it affects only you\./)).toBeTruthy();
});

test("Members see a shared service but cannot edit or remove it", async () => {
  providersApi([ollama]);
  const user = userEvent.setup();
  member(<AiProviders />);
  await user.click(await screen.findByRole("button", { name: /^OpenAI-compatible/ }));
  expect(screen.queryByRole("button", { name: "Remove provider" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Edit connection" })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Done" }));
});

test("a Member cannot confirm a keyless shared host after the server classifies it", async () => {
  const api = providersApi();
  api.route(`POST ${path}`, { status: 409, body: { code: "confirm_host", error: "Confirm this host." } });
  const user = userEvent.setup();
  member(<AiProviders />);
  await user.click(await screen.findByRole("button", { name: "Add a provider" }));
  await user.click(screen.getByRole("button", { name: /^OpenAI-compatible/ }));
  await user.click(screen.getByRole("button", { name: /^Ollama/ }));
  await user.click(screen.getByRole("button", { name: "Connect" }));
  await screen.findByRole("heading", { name: "Ask an Admin to add this" });
  expect(screen.getByText("Shared local service · set up by an Admin")).toBeTruthy();
  expect(screen.getByText("http://ollama:11434/v1")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Confirm host & connect" })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByLabelText("API key (optional)")).toBeTruthy();
  expect(api.sent("POST", path)).toHaveLength(1);
});

test("Members can create and edit a keyless personal HTTPS service", async () => {
  const api = providersApi();
  const address = "https://models.example.org/v1";
  const personal = { ...router, address, confirmed_host: null, has_key: false };
  api.route(`POST ${path}`, { status: 201, body: personal });
  api.route(`PUT ${path}/${personal.id}`, { body: personal });
  const user = userEvent.setup();
  member(<AiProviders />);
  await user.click(await screen.findByRole("button", { name: "Add a provider" }));
  await user.click(screen.getByRole("button", { name: /^OpenAI-compatible/ }));
  expect(screen.getByLabelText("API key (optional)")).toBeTruthy();
  await user.type(screen.getByLabelText("Address"), address);
  await user.click(screen.getByRole("button", { name: "Connect" }));
  await user.click(await screen.findByRole("button", { name: "Edit connection" }));
  await user.click(screen.getByRole("button", { name: "Check and save" }));
  await screen.findByText("Saved after a successful check");
  expect(nth(api.sent("POST", path), 0).body).toEqual({ kind: personal.kind, address });
  expect(nth(api.sent("PUT", `${path}/${personal.id}`), 0).body).toEqual({ revision: personal.updated_at, address });
});

test("the workshop's shared local service is marked, and removing it says everyone stops using it", async () => {
  providersApi([anthropic, ollama]);
  const user = userEvent.setup();
  render(<AiProviders />);
  const row = await screen.findByRole("button", { name: /^OpenAI-compatible/ });
  expect(row.textContent).toContain("Shared local service · No key · Everyone can use it");
  expect(screen.getByRole("button", { name: /^Anthropic/ }).textContent).toContain("Key saved");
  await user.click(row);
  expect(screen.getByText("Shared local service · everyone in the workshop can use it")).toBeTruthy();
  expect(screen.getByText(/shared with the workshop.*Removing it removes it for everyone\./)).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Remove provider" }));
  expect(screen.getByRole("alertdialog").textContent).toContain(
    "This shared local service is removed for everyone in the workshop. Invoice-model choices on it are removed for everyone who chose one.",
  );
});

test("an edit with no key keeps the saved key, names the revision it read, and never sends the kind", async () => {
  const api = providersApi([anthropic]);
  api.route(`PUT ${path}/${anthropic.id}`, { body: anthropic });
  const user = await open(/^Anthropic/);
  await user.click(screen.getByRole("button", { name: "Edit connection" }));
  expect(screen.getByRole("heading", { name: "Edit Anthropic connection" })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Check and save" }));

  await screen.findByText("Saved after a successful check");
  expect(api.sent("PUT", `${path}/${anthropic.id}`).map(({ body }) => body)).toEqual([
    { revision: anthropic.updated_at },
  ]);
});

test("an edit that keeps the address keeps its confirmed host", async () => {
  const api = providersApi([router]);
  api.route(`PUT ${path}/${router.id}`, { body: router });
  const user = await open(/^OpenAI-compatible/);
  await user.click(screen.getByRole("button", { name: "Edit connection" }));
  await user.type(screen.getByLabelText("API key (optional)"), key);
  await user.click(screen.getByRole("button", { name: "Check and save" }));

  await screen.findByText("Saved after a successful check");
  expect(api.sent("PUT", `${path}/${router.id}`).map(({ body }) => body)).toEqual([
    { address: router.address, confirmed_host: "router.local:4000", key, revision: router.updated_at },
  ]);
});

test("a key added to the shared local service is refused, with the reason, and nothing saved", async () => {
  const api = providersApi([ollama]);
  const scope =
    "This would change who can use the connection. Connect a new one instead: a local service with no key is shared with the workshop, and any other connection is yours alone.";
  api.route(`PUT ${path}/${ollama.id}`, { status: 422, body: { error: scope } });
  const user = await open(/^OpenAI-compatible/);
  await user.click(screen.getByRole("button", { name: "Edit connection" }));
  expect(screen.getByText("Shared local service · everyone in the workshop can use it")).toBeTruthy();
  await user.type(screen.getByLabelText("API key (optional)"), key);
  await user.click(screen.getByRole("button", { name: "Check and save" }));

  expect((await screen.findByRole("alert")).textContent).toBe(`${scope} Nothing was saved.`);
});

test("an edit to a new address asks for that host again", async () => {
  const api = providersApi([ollama]);
  api.route(`PUT ${path}/${ollama.id}`, { status: 409, body: { code: "confirm_host", error: "Confirm this host." } });
  const user = await open(/^OpenAI-compatible/);
  await user.click(screen.getByRole("button", { name: "Edit connection" }));
  const address = screen.getByLabelText("Address");
  await user.clear(address);
  await user.type(address, "http://studio.local:1234/v1");
  await user.click(screen.getByRole("button", { name: "Check and save" }));

  await screen.findByRole("heading", { name: "Allow this address?" });
  expect(api.sent("PUT", `${path}/${ollama.id}`)[0]?.body).toEqual({
    address: "http://studio.local:1234/v1",
    revision: ollama.updated_at,
  });
});

test("cancelling an edit returns to the provider", async () => {
  providersApi([anthropic]);
  const user = await open(/^Anthropic/);
  await user.click(screen.getByRole("button", { name: "Edit connection" }));
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByRole("button", { name: "Remove provider" })).toBeTruthy();
});

test("removing a provider asks first, then removes it from the list", async () => {
  const api = providersApi([anthropic, ollama]);
  api.route(`DELETE ${path}/${anthropic.id}`, { status: 204 });
  const user = await open(/^Anthropic/);
  await user.click(screen.getByRole("button", { name: "Remove provider" }));
  const dialog = screen.getByRole("alertdialog", { name: "Remove Anthropic?" });
  expect(dialog.textContent).toContain(
    "You stop using this connection, and its saved key is deleted. Your invoice-model choices on it are removed. If that removes your preferred model, your backup becomes the preferred model. Nobody else is affected.",
  );
  await user.click(within(dialog).getByRole("button", { name: "Remove provider" }));

  await screen.findByRole("button", { name: "Add a provider" });
  expect(screen.queryByRole("button", { name: /^Anthropic/ })).toBeNull();
  expect(screen.getByRole("button", { name: /^OpenAI-compatible/ })).toBeTruthy();
});

test("a provider already removed elsewhere leaves the list", async () => {
  const api = providersApi([anthropic]);
  api.route(`DELETE ${path}/${anthropic.id}`, { status: 404 });
  const user = await open(/^Anthropic/);
  await user.click(screen.getByRole("button", { name: "Remove provider" }));
  await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Remove provider" }));
  expect((await screen.findByText(/No AI provider is connected/)).textContent).toBeTruthy();
});

test("a failed removal stays in the dialog and says why", async () => {
  const api = providersApi([anthropic]);
  api.route(`DELETE ${path}/${anthropic.id}`, { status: 500 });
  const user = await open(/^Anthropic/);
  await user.click(screen.getByRole("button", { name: "Remove provider" }));
  const dialog = screen.getByRole("alertdialog");
  await user.click(within(dialog).getByRole("button", { name: "Remove provider" }));
  expect((await within(dialog).findByRole("alert")).textContent).toBe("Could not remove the provider.");
  await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("alertdialog")).toBeNull();

  await user.click(screen.getByRole("button", { name: "Remove provider" }));
  expect(within(screen.getByRole("alertdialog")).queryByRole("alert")).toBeNull();
});

test("a removal in progress cannot be dismissed, so its result cannot replace a later choice", async () => {
  const api = providersApi([anthropic]);
  let finish = () => {};
  api.route(
    `DELETE ${path}/${anthropic.id}`,
    () =>
      new Promise((resolve) => {
        finish = () => resolve({ status: 204 });
      }),
  );
  const user = await open(/^Anthropic/);
  await user.click(screen.getByRole("button", { name: "Remove provider" }));
  const dialog = screen.getByRole("alertdialog");
  await user.click(within(dialog).getByRole("button", { name: "Remove provider" }));
  await within(dialog).findByRole("button", { name: "Removing…" });
  await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(screen.getByRole("alertdialog")).toBeTruthy();

  finish();
  expect((await screen.findByText(/No AI provider is connected/)).textContent).toBeTruthy();
});

test("a change refused for a session that ended sends Settings to sign-in", async () => {
  const api = providersApi([anthropic]);
  api.route(`DELETE ${path}/${anthropic.id}`, { status: 401 });
  const user = await open(/^Anthropic/);
  await user.click(screen.getByRole("button", { name: "Remove provider" }));
  const dialog = screen.getByRole("alertdialog");
  await user.click(within(dialog).getByRole("button", { name: "Remove provider" }));
  expect((await within(dialog).findByRole("alert")).textContent).toBe("Sign in again to continue.");
  expect(api.navigations()).toEqual(["/login?next=%2Fsettings"]);
});

test("a native provider already connected is shown but cannot be chosen again; a compatible server always can", async () => {
  providersApi([anthropic, ollama]);
  const user = userEvent.setup();
  render(<AiProviders />);
  await user.click(await screen.findByRole("button", { name: "Add a provider" }));
  const kinds = within(screen.getByRole("list", { name: "Provider kinds" }));

  const connected = kinds.getByRole("button", { name: /^Anthropic/ }) as HTMLButtonElement;
  expect(connected.disabled).toBe(true);
  expect(connected.textContent).toContain("Already connected");
  for (const name of [/^OpenAI(?!-)/, /^Google Gemini/, /^OpenAI-compatible/]) {
    const open = kinds.getByRole("button", { name }) as HTMLButtonElement;
    expect(open.disabled).toBe(false);
    expect(open.textContent).not.toContain("Already connected");
  }
});

test("Choose a provider reads the list again, so a provider removed elsewhere can be chosen again", async () => {
  const api = providersApi([anthropic]);
  const user = userEvent.setup();
  render(<AiProviders />);
  await screen.findByRole("button", { name: /^Anthropic/ });
  api.route(`GET ${path}`, { body: { providers: [], keeps_keys: true } });
  await user.click(screen.getByRole("button", { name: "Add a provider" }));

  const kinds = within(await screen.findByRole("list", { name: "Provider kinds" }));
  const anthropicRow = kinds.getByRole("button", { name: /^Anthropic/ }) as HTMLButtonElement;
  expect(anthropicRow.disabled).toBe(false);
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("button", { name: /^Anthropic/ })).toBeNull();
});

test("While the list is read again, a provider can't be opened from under the chooser", async () => {
  const api = providersApi([anthropic]);
  const user = userEvent.setup();
  render(<AiProviders />);
  const row = (await screen.findByRole("button", { name: /^Anthropic/ })) as HTMLButtonElement;
  let answer: (reply: { body: unknown }) => void = () => {};
  api.route(`GET ${path}`, () => new Promise((resolve) => (answer = resolve)));
  await user.click(screen.getByRole("button", { name: "Add a provider" }));

  await waitFor(() => expect(row.disabled).toBe(true));
  answer({ body: { providers: [anthropic], keeps_keys: true } });
  expect(await screen.findByRole("list", { name: "Provider kinds" })).toBeTruthy();
});
