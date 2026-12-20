import { expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { AiProviders } from "../section";
import { anthropic, key, ollama, path, providersApi } from "./fixtures";

const moved = { ...ollama, address: "http://studio.local:1234/v1", updated_at: "2026-12-19T11:00:00Z" };

function listed(...providers: (typeof ollama)[]) {
  return { body: { providers, keeps_keys: true } };
}

async function editOllama() {
  const user = userEvent.setup();
  render(<AiProviders />);
  await user.click(await screen.findByRole("button", { name: /^OpenAI-compatible/ }));
  await user.click(screen.getByRole("button", { name: "Edit connection" }));
  return user;
}

test("a visitor with no profile is asked to sign in here, without leaving Settings", async () => {
  const api = providersApi();
  api.route(`GET ${path}`, { status: 401 });
  render(<AiProviders />);
  expect(await screen.findByText(/Sign in with your profile to connect AI providers/)).toBeTruthy();
  expect(api.navigations()).toEqual([]);
  await userEvent.setup().click(screen.getByRole("button", { name: "Sign in" }));
  expect(api.navigations()).toEqual(["/login?next=%2Fsettings"]);
});

test("a stopped check keeps the card busy until the list has been read again", async () => {
  const api = providersApi([ollama]);
  api.route(`PUT ${path}/${ollama.id}`, () => new Promise(() => {}));
  const user = await editOllama();
  await user.click(screen.getByRole("button", { name: "Check and save" }));
  let answer = (_: ReturnType<typeof listed>) => {};
  api.route(`GET ${path}`, () => new Promise((resolve) => (answer = resolve)));
  await user.click(await screen.findByRole("button", { name: "Cancel" }));
  expect(screen.getByRole("status").textContent).toContain("checking the connection");
  expect(screen.queryByRole("button", { name: "Check and save" })).toBeNull();

  answer(listed(moved));
  await screen.findByRole("button", { name: "Check and save" });
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByRole("heading", { name: `OpenAI-compatible · ${moved.address}` })).toBeTruthy();
});

test("a stopped check whose list cannot be read says it may have been saved, and the list can be read again", async () => {
  const api = providersApi();
  api.route(`POST ${path}`, () => new Promise(() => {}));
  const user = userEvent.setup();
  render(<AiProviders />);
  await user.click(await screen.findByRole("button", { name: "Add a provider" }));
  await user.click(screen.getByRole("button", { name: /^Anthropic/ }));
  await user.type(screen.getByLabelText("API key"), key);
  await user.click(screen.getByRole("button", { name: "Connect" }));
  api.route(`GET ${path}`, { status: 500 });
  await user.click(await screen.findByRole("button", { name: "Cancel" }));
  expect((await screen.findByRole("alert")).textContent).toContain("It may have been saved.");

  await user.click(screen.getByRole("button", { name: "Change provider" }));
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByRole("alert").textContent).toContain("may be out of date");
  await user.click(screen.getByRole("button", { name: "Read again" }));
  expect((await screen.findByRole("alert")).textContent).toBe("Could not read the AI providers.");

  api.route(`GET ${path}`, listed(anthropic));
  await user.click(screen.getByRole("button", { name: "Read again" }));
  await screen.findByRole("button", { name: /^Anthropic/ });
  expect(screen.queryByRole("alert")).toBeNull();
});

test("an edit someone else overtook says so, keeps the draft, and saves against the provider as it is now", async () => {
  const api = providersApi([ollama]);
  api.route(`PUT ${path}/${ollama.id}`, ({ body }) =>
    (body as { revision: string }).revision === moved.updated_at
      ? { body: { ...moved, has_key: true } }
      : {
          status: 409,
          body: { code: "provider_changed", error: "This provider was changed while you were editing it." },
        },
  );
  const user = await editOllama();
  api.route(`GET ${path}`, listed(moved));
  await user.type(screen.getByLabelText("API key (optional)"), key);
  await user.click(screen.getByRole("button", { name: "Check and save" }));

  expect((await screen.findByRole("alert")).textContent).toBe("This provider was changed while you were editing it.");
  expect((screen.getByLabelText("API key (optional)") as HTMLInputElement).value).toBe(key);
  await user.click(screen.getByRole("button", { name: "Check and save" }));
  await screen.findByText("Saved after a successful check");
  expect(api.sent("PUT", `${path}/${ollama.id}`).map(({ body }) => (body as { revision: string }).revision)).toEqual([
    ollama.updated_at,
    moved.updated_at,
  ]);
});

test("an edit of a provider someone else removed returns to the list", async () => {
  const api = providersApi([ollama]);
  api.route(`PUT ${path}/${ollama.id}`, { status: 409, body: { code: "provider_changed", error: "Changed." } });
  const user = await editOllama();
  api.route(`GET ${path}`, listed());
  await user.click(screen.getByRole("button", { name: "Check and save" }));
  expect(await screen.findByText(/No AI provider is connected/)).toBeTruthy();
});
