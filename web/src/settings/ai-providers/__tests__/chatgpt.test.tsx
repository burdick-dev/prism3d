import { expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { Provider } from "../api";
import { AiProviders } from "../section";
import { anthropic, path, providersApi } from "./fixtures";

const start = "/api/ai/chatgpt/sign-in";
const finish = "/api/ai/chatgpt/sign-in/finish";
const pasted = "http://127.0.0.1:1455/auth/callback?code=c1&state=s1";

const chatgpt: Provider = {
  id: "8f0c7c56-0f47-4c3a-9f61-3a3f7f4fd003",
  kind: "chatgpt",
  address: null,
  confirmed_host: null,
  has_key: true,
  shared: false,
  updated_at: "2026-12-19T10:00:00Z",
};

/** The fake answers each sign-in started with an address of its own, numbered. */
function signInApi(providers: Provider[] = []) {
  const api = providersApi(providers);
  let started = 0;
  api.route(`POST ${start}`, () => {
    started += 1;
    return { body: { address: `https://auth.example/authorize?state=s${started}` } };
  });
  return api;
}

async function openSignIn() {
  const user = userEvent.setup();
  render(<AiProviders />);
  await user.click(await screen.findByRole("button", { name: "Add a provider" }));
  await user.click(screen.getByRole("button", { name: /^ChatGPT/ }));
  return user;
}

/** Step 1's link, once the sign-in it opens has started. */
async function continueLink() {
  return (await screen.findByRole("link", { name: "Continue with ChatGPT" })) as HTMLAnchorElement;
}

async function toPaste(user: ReturnType<typeof userEvent.setup>) {
  const link = await continueLink();
  link.addEventListener("click", (event) => event.preventDefault());
  await user.click(link);
}

test("ChatGPT is offered as a subscription after xAI, and greyed out once connected", async () => {
  providersApi([anthropic]);
  const user = userEvent.setup();
  const { unmount } = render(<AiProviders />);
  await user.click(await screen.findByRole("button", { name: "Add a provider" }));
  const kinds = within(screen.getByRole("list", { name: "Provider kinds" }));
  const names = kinds.getAllByRole("button").map((row) => row.firstChild?.textContent);
  expect(names.indexOf("ChatGPT")).toBe(names.indexOf("xAI") + 1);
  expect(kinds.getByRole("button", { name: /^ChatGPT/ }).getAttribute("data-connects-by")).toBe("subscription");
  unmount();

  providersApi([chatgpt]);
  render(<AiProviders />);
  expect((await screen.findByRole("button", { name: /^ChatGPT/ })).getAttribute("data-saved")).toBe("sign_in");
  await user.click(screen.getByRole("button", { name: "Add a provider" }));
  const row = within(await screen.findByRole("list", { name: "Provider kinds" })).getByRole("button", {
    name: /^ChatGPT/,
  }) as HTMLButtonElement;
  expect(row.disabled).toBe(true);
  expect(row.getAttribute("data-taken")).toBe("connected");
});

test("signing in opens ChatGPT in a new tab and connects it from the pasted address, with the plan notice once and the pasted code absent", async () => {
  const api = signInApi();
  api.route(`POST ${finish}`, { status: 201, body: chatgpt });
  const user = await openSignIn();
  expect(screen.getByRole("heading", { name: "Connect ChatGPT" })).toBeTruthy();
  const link = await continueLink();
  expect(link.href).toBe("https://auth.example/authorize?state=s1");
  expect(link.target).toBe("_blank");
  await toPaste(user);

  const finishButton = screen.getByRole("button", { name: "Finish sign-in" }) as HTMLButtonElement;
  expect(finishButton.disabled).toBe(true);
  await user.type(screen.getByLabelText("Address of the page that didn’t load"), ` ${pasted} `);
  await user.click(finishButton);

  const heading = await screen.findByRole("heading", { name: "You’re using your ChatGPT plan" });
  const notice = within(heading.closest("dialog") as HTMLElement);
  expect(api.sent("POST", finish).map(({ body }) => body)).toEqual([{ address: pasted }]);
  expect(notice.getByRole("link", { name: "Manage usage ↗" }).getAttribute("href")).toBe(
    "https://chatgpt.com/settings/usage",
  );
  await user.click(notice.getByRole("button", { name: "Got it" }));
  expect(screen.queryByRole("heading", { name: "You’re using your ChatGPT plan" })).toBeNull();
  expect(screen.getByText("Signed in · not shown again")).toBeTruthy();
  expect(screen.getByRole("status").textContent).toBe("Saved after a successful sign-in");
  expect(screen.getByRole("link", { name: "Learn more ↗" }).getAttribute("href")).toBe("https://help.openai.com");
  expect(document.body.textContent).not.toContain("code=c1"); // allow-text-assert: the sign-in code is absent
  await user.click(screen.getByRole("button", { name: "Done" }));
  expect(screen.getByRole("button", { name: /^ChatGPT/ }).getAttribute("data-saved")).toBe("sign_in");
});

test("a sign-in that does not finish says why, saves nothing, and opens a fresh sign-in", async () => {
  const api = signInApi();
  const expired = "This sign-in expired or was already used. Open sign-in again.";
  api.route(`POST ${finish}`, { status: 502, body: { code: "sign_in_expired", error: expired } });
  const user = await openSignIn();
  await toPaste(user);
  await user.type(screen.getByLabelText("Address of the page that didn’t load"), pasted);
  await user.click(screen.getByRole("button", { name: "Finish sign-in" }));

  expect((await screen.findByRole("alert")).textContent).toBe(`${expired} Nothing was saved.`);
  const again = (await screen.findByRole("link", { name: "Open sign-in again" })) as HTMLAnchorElement;
  expect(again.href).toBe("https://auth.example/authorize?state=s2");
  await user.type(screen.getByLabelText("Address of the page that didn’t load"), "x");
  expect(screen.queryByRole("alert")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByRole("heading", { name: "Connect ChatGPT" })).toBeTruthy();
});

test("a plan whose usage limit is reached offers Manage usage instead of finishing", async () => {
  const api = signInApi();
  const limit = "Your ChatGPT plan's usage limit for Prism3D is reached.";
  api.route(`POST ${finish}`, { status: 502, body: { code: "usage_limit", error: limit } });
  const user = await openSignIn();
  await toPaste(user);
  await user.type(screen.getByLabelText("Address of the page that didn’t load"), pasted);
  await user.click(screen.getByRole("button", { name: "Finish sign-in" }));

  expect((await screen.findByRole("alert")).textContent).toBe(`${limit} Nothing was saved.`);
  expect(screen.getByRole("link", { name: "Manage usage ↗" }).getAttribute("href")).toBe(
    "https://chatgpt.com/settings/usage",
  );
  expect(screen.queryByRole("button", { name: "Finish sign-in" })).toBeNull();
});

test("a sign-in that could not start says so and can start again", async () => {
  const api = providersApi();
  api.route(`POST ${start}`, { status: 409, body: { error: "This server cannot keep a provider key." } });
  const user = await openSignIn();
  expect((await screen.findByRole("alert")).textContent).toBe("This server cannot keep a provider key.");
  api.route(`POST ${start}`, { body: { address: "https://auth.example/authorize?state=later" } });
  await user.click(screen.getByRole("button", { name: "Try again" }));
  expect((await continueLink()).href).toBe("https://auth.example/authorize?state=later");
  await user.click(screen.getByRole("button", { name: "Change provider" }));
  expect(screen.getByRole("heading", { name: "Choose a provider" })).toBeTruthy();
});

/** Pastes the address and finishes, with the finish left waiting; answers the reads made so far. */
async function finishing(api: ReturnType<typeof signInApi>, user: ReturnType<typeof userEvent.setup>) {
  api.route(`POST ${finish}`, () => new Promise(() => {}));
  await toPaste(user);
  await user.type(screen.getByLabelText("Address of the page that didn’t load"), pasted);
  await user.click(screen.getByRole("button", { name: "Finish sign-in" }));
  expect((await screen.findByRole("status")).textContent).toBe("Signing in to ChatGPT…");
}

test("stopping a sign-in as it finishes goes back to pasting with a fresh sign-in", async () => {
  const api = signInApi();
  const user = await openSignIn();
  await finishing(api, user);

  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(await screen.findByRole("heading", { name: "Finish signing in at ChatGPT" })).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
  const again = (await screen.findByRole("link", { name: "Open sign-in again" })) as HTMLAnchorElement;
  expect(again.href).toBe("https://auth.example/authorize?state=s2");
});

test("a sign-in the server saved before it was stopped shows ChatGPT connected", async () => {
  const api = signInApi();
  const user = await openSignIn();
  await finishing(api, user);
  api.route(`GET ${path}`, { body: { providers: [chatgpt], keeps_keys: true } });

  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(await screen.findByRole("heading", { name: "ChatGPT" })).toBeTruthy();
  expect(screen.queryByRole("heading", { name: "Finish signing in at ChatGPT" })).toBeNull();
});

test("a stopped sign-in whose list can't be read again says ChatGPT may be connected", async () => {
  const api = signInApi();
  const user = await openSignIn();
  await finishing(api, user);
  api.route(`GET ${path}`, { status: 500, body: { error: "down" } });

  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect((await screen.findByRole("alert")).textContent).toBe(
    "The providers could not be read again. ChatGPT may have been connected meanwhile.",
  );
  expect(screen.getByRole("heading", { name: "Finish signing in at ChatGPT" })).toBeTruthy();
});

test("a fresh sign-in that can't start after a failed finish offers Try again", async () => {
  const api = signInApi();
  const expired = "This sign-in expired or was already used. Open sign-in again.";
  api.route(`POST ${finish}`, { status: 502, body: { code: "sign_in_expired", error: expired } });
  const user = await openSignIn();
  await toPaste(user);
  api.route(`POST ${start}`, { status: 502, body: { error: "ChatGPT could not be reached." } });
  await user.type(screen.getByLabelText("Address of the page that didn’t load"), pasted);
  await user.click(screen.getByRole("button", { name: "Finish sign-in" }));

  expect(await screen.findByText("ChatGPT could not be reached.")).toBeTruthy();
  expect(screen.queryByRole("link", { name: "Open sign-in again" })).toBeNull();
  api.route(`POST ${start}`, { body: { address: "https://auth.example/authorize?state=later" } });
  await user.click(screen.getByRole("button", { name: "Try again" }));
  const again = (await screen.findByRole("link", { name: "Open sign-in again" })) as HTMLAnchorElement;
  expect(again.href).toBe("https://auth.example/authorize?state=later");
});

test("signing in again replaces the saved sign-in without the plan notice", async () => {
  const api = signInApi([chatgpt]);
  const renewed = { ...chatgpt, updated_at: "2026-12-20T10:00:00Z" };
  api.route(`POST ${finish}`, { body: renewed });
  const user = userEvent.setup();
  render(<AiProviders />);
  await user.click(await screen.findByRole("button", { name: /^ChatGPT/ }));
  expect(screen.getByText(/replaces the saved sign-in only once the new one completes/)).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Sign in again" }));
  expect(screen.getByRole("heading", { name: "Sign in to ChatGPT again" })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  await user.click(screen.getByRole("button", { name: "Sign in again" }));
  await toPaste(user);
  await user.type(screen.getByLabelText("Address of the page that didn’t load"), pasted);
  await user.click(screen.getByRole("button", { name: "Finish sign-in" }));

  expect((await screen.findByRole("status")).textContent).toBe("Saved after a successful sign-in");
  expect(screen.queryByRole("heading", { name: "You’re using your ChatGPT plan" })).toBeNull();
  const replacing = { id: chatgpt.id, revision: chatgpt.updated_at };
  expect(api.sent("POST", start).map(({ body }) => body)).toEqual([{ replacing }, { replacing }]);
});

test("ChatGPT removal describes deletion of the saved sign-in before confirmation", async () => {
  providersApi([chatgpt]);
  const user = userEvent.setup();
  render(<AiProviders />);
  await user.click(await screen.findByRole("button", { name: /^ChatGPT/ }));
  await user.click(screen.getByRole("button", { name: "Remove provider" }));

  const dialog = screen.getByRole("alertdialog", { description: (text) => text.length > 0 });
  const description = dialog.ownerDocument.getElementById(dialog.getAttribute("aria-describedby") ?? "");
  expect(description?.getAttribute("data-warning")).toBe("delete_saved_sign_in");
});

test("a sign-in over a connection changed meanwhile shows ChatGPT as it is now", async () => {
  const api = signInApi([chatgpt]);
  const changed = "This provider was changed while you were editing it. Check it and save again.";
  const renewed = { ...chatgpt, updated_at: "2026-12-20T11:00:00Z" };
  api.route(`POST ${finish}`, () => {
    api.route(`GET ${path}`, { body: { providers: [renewed], keeps_keys: true } });
    return { status: 409, body: { code: "provider_changed", error: changed } };
  });
  const user = userEvent.setup();
  render(<AiProviders />);
  await user.click(await screen.findByRole("button", { name: /^ChatGPT/ }));
  await user.click(screen.getByRole("button", { name: "Sign in again" }));
  await toPaste(user);
  await user.type(screen.getByLabelText("Address of the page that didn’t load"), pasted);
  await user.click(screen.getByRole("button", { name: "Finish sign-in" }));

  expect((await screen.findByRole("alert")).textContent).toContain(changed);
  expect(screen.getByRole("button", { name: "Sign in again" })).toBeTruthy();
});

test("a first sign-in refused as changed while ChatGPT is still not connected says why", async () => {
  const api = signInApi();
  const changed = "This provider was changed while you were editing it. Check it and save again.";
  api.route(`POST ${finish}`, { status: 409, body: { code: "provider_changed", error: changed } });
  const user = await openSignIn();
  await toPaste(user);
  await user.type(screen.getByLabelText("Address of the page that didn’t load"), pasted);
  await user.click(screen.getByRole("button", { name: "Finish sign-in" }));

  expect((await screen.findByRole("alert")).textContent).toBe(`${changed} Nothing was saved.`);
  expect(api.sent("POST", start).map(({ body }) => body)).toEqual([{}, {}]);
});
