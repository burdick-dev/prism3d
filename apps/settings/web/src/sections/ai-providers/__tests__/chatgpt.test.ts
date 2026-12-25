import { expect, test } from "bun:test";
import { waitFor, within } from "@testing-library/dom";
import {
  anthropic,
  button,
  chatgpt,
  choose,
  click,
  delay,
  edit,
  type Fixture,
  finish,
  fixture,
  input,
  list,
  open,
  openWithoutNavigation,
  pasted,
  refusal,
  start,
} from "./fixture";

function signInFixture(connected = false) {
  const f = fixture();
  f.listed(connected ? [chatgpt] : [anthropic]);
  let attempt = 0;
  f.route("POST", start, () => Response.json({ address: `https://chatgpt.invalid/authorize?attempt=${++attempt}` }));
  f.mount();
  return f;
}

function continueLink({ ui }: Fixture) {
  return ui.findByRole("link", { name: "Continue with ChatGPT" });
}

async function toPaste(f: Fixture) {
  openWithoutNavigation(await continueLink(f));
  return f.ui.findByLabelText("Address of the page that didn’t load");
}

async function submit(f: Fixture, address = pasted) {
  edit(await f.ui.findByLabelText("Address of the page that didn’t load"), address);
  await waitFor(() => expect(button(f.ui.getByRole("button", { name: "Finish sign-in" })).disabled).toBe(false));
  click(f.ui.getByRole("button", { name: "Finish sign-in" }));
}

test("ChatGPT is a subscription beside xAI and OpenAI's API key, and cannot be added twice", async () => {
  const f = signInFixture(true);
  expect((await f.ui.findByRole("button", { name: /^ChatGPT/ })).dataset["saved"]).toBe("sign_in");
  click(f.ui.getByRole("button", { name: "Add a provider" }));
  const kinds = within(await f.ui.findByRole("list", { name: "Provider kinds" }));
  const entry = kinds.getByRole("button", { name: /^ChatGPT/ });
  expect(entry.dataset["connectsBy"]).toBe("subscription");
  expect(button(entry).disabled).toBe(true);
  expect(kinds.getAllByRole("button").indexOf(entry)).toBe(4);
  expect(button(kinds.getByRole("button", { name: /^OpenAI Native/ })).disabled).toBe(false);
});

test("ChatGPT removal describes deletion of the saved sign-in before confirmation", async () => {
  const f = signInFixture(true);
  await open(f, /^ChatGPT/);
  click(f.ui.getByRole("button", { name: "Remove provider" }));

  const dialog = await f.ui.findByRole("alertdialog", { description: (text) => text.length > 0 });
  const description = dialog.ownerDocument.getElementById(dialog.getAttribute("aria-describedby") ?? "");
  expect(description?.getAttribute("data-warning")).toBe("delete_saved_sign_in");
});

test("the pasted ChatGPT return finishes through the host and clears the code, showing the plan notice once", async () => {
  const f = signInFixture();
  f.route("POST", finish, () => {
    f.listed([anthropic, chatgpt]);
    return Response.json(chatgpt, { status: 201 });
  });
  await choose(f, /^ChatGPT/);
  const link = await continueLink(f);
  expect([link.getAttribute("href"), link.getAttribute("target"), link.getAttribute("rel")]).toEqual([
    "https://chatgpt.invalid/authorize?attempt=1",
    "_blank",
    "noreferrer",
  ]);
  await toPaste(f);
  expect(button(f.ui.getByRole("button", { name: "Finish sign-in" })).disabled).toBe(true);
  await submit(f, ` ${pasted} `);
  const modal = within(await f.ui.findByRole("dialog", { name: "You’re using your ChatGPT plan" }));
  expect(f.sent("POST", finish)).toEqual([{ address: pasted }]);
  expect(modal.getByRole("link", { name: "Manage usage ↗" }).getAttribute("href")).toBe(
    "https://chatgpt.com/settings/usage",
  );
  expect(f.ui.queryByLabelText("Address of the page that didn’t load")).toBeNull();
  expect(f.element.textContent).not.toContain("fixture-code"); // allow-text-assert: the one-time code is absent
  click(modal.getByRole("button", { name: "Got it" }));
  await waitFor(() => expect(f.ui.queryByRole("dialog") === null).toBe(true));
  expect(f.ui.getByRole("link", { name: "OpenAI Help ↗" }).getAttribute("href")).toBe("https://help.openai.com");
  click(f.ui.getByRole("button", { name: "Done" }));
  await open(f, /^ChatGPT/);
  expect(f.ui.queryByRole("dialog")).toBeNull();
  expect(f.ui.queryByRole("status")).toBeNull();
});

test("refused ChatGPT returns redact both the complete address and bare code and use a fresh attempt", async () => {
  const f = signInFixture();
  f.route("POST", finish, () => refusal(502, "sign_in_expired", `Refused ${pasted} and fixture-code`));
  await choose(f, /^ChatGPT/);
  await toPaste(f);
  await submit(f);
  const alert = await f.ui.findByRole("alert");
  expect(alert.dataset["error"]).toBe("sign_in_expired");
  expect(alert.textContent).not.toContain("fixture-code"); // allow-text-assert: the one-time code is absent from the error
  expect(input(f.ui.getByLabelText("Address of the page that didn’t load")).value).toBe("");
  const again = await f.ui.findByRole("link", { name: "Open sign-in again" });
  expect(again.getAttribute("href")).toBe("https://chatgpt.invalid/authorize?attempt=2");
  edit(f.ui.getByLabelText("Address of the page that didn’t load"), "new-fixture-address");
  await waitFor(() => expect(f.ui.queryByRole("alert") === null).toBe(true));
  click(f.ui.getByRole("button", { name: "Cancel" }));
  await f.ui.findByRole("heading", { name: "Connect ChatGPT" });
});

test("a ChatGPT usage limit offers Manage usage rather than another finish submit", async () => {
  const f = signInFixture();
  f.route("POST", finish, () => refusal(502, "usage_limit"));
  await choose(f, /^ChatGPT/);
  await toPaste(f);
  await submit(f);
  expect((await f.ui.findByRole("alert")).dataset["error"]).toBe("usage_limit");
  expect(f.ui.queryByRole("button", { name: "Finish sign-in" })).toBeNull();
  expect(f.ui.getByRole("link", { name: "Manage usage ↗" }).getAttribute("href")).toBe(
    "https://chatgpt.com/settings/usage",
  );
});

test("an unavailable ChatGPT start can be retried without leaving the Settings card", async () => {
  const f = signInFixture();
  f.route("POST", start, () => refusal(409, "no_settings_key"));
  await choose(f, /^ChatGPT/);
  expect((await f.ui.findByRole("alert")).dataset["error"]).toBe("no_settings_key");
  f.route("POST", start, () => Response.json({ address: "https://chatgpt.invalid/new-attempt" }));
  click(f.ui.getByRole("button", { name: "Try again" }));
  expect((await continueLink(f)).getAttribute("href")).toBe("https://chatgpt.invalid/new-attempt");
  click(f.ui.getByRole("button", { name: "Change provider" }));
  await f.ui.findByRole("list", { name: "Provider kinds" });
  expect(f.sent("POST", finish)).toEqual([]);
});

test("a ChatGPT start with a non-HTTPS link is refused without exposing a navigation target", async () => {
  const f = signInFixture();
  f.route("POST", start, () => Response.json({ address: "http://chatgpt.invalid/authorize" }));
  await choose(f, /^ChatGPT/);
  expect((await f.ui.findByRole("alert")).dataset["error"]).toBe("unreachable");
  expect(f.ui.queryByRole("link", { name: "Continue with ChatGPT" })).toBeNull();
  expect(f.sent("POST", finish)).toEqual([]);
  f.route("POST", start, () => Response.json({ address: "https://chatgpt.invalid/redirect" }));
  click(f.ui.getByRole("button", { name: "Try again" }));
  expect((await continueLink(f)).getAttribute("href")).toBe("https://chatgpt.invalid/redirect");
});

test("a failed finish and failed restart preserve recovery in the paste step", async () => {
  const f = signInFixture();
  f.route("POST", finish, () => refusal(502, "sign_in_expired"));
  await choose(f, /^ChatGPT/);
  await toPaste(f);
  f.route("POST", start, () => refusal(502, "start_unavailable"));
  await submit(f);
  await f.ui.findByRole("button", { name: "Try again" });
  expect(f.ui.getAllByRole("alert").map((alert) => alert.dataset["error"])).toEqual([
    "sign_in_expired",
    "start_unavailable",
  ]);
  f.route("POST", start, () => Response.json({ address: "https://chatgpt.invalid/recovered" }));
  click(f.ui.getByRole("button", { name: "Try again" }));
  expect((await f.ui.findByRole("link", { name: "Open sign-in again" })).getAttribute("href")).toBe(
    "https://chatgpt.invalid/recovered",
  );
});

async function stopFinish(f: Fixture) {
  const answer = delay();
  f.route("POST", finish, () => answer.promise);
  await choose(f, /^ChatGPT/);
  await toPaste(f);
  await submit(f);
  expect((await f.ui.findByRole("status")).dataset["state"]).toBe("chatgpt_finishing");
  return answer;
}

test("cancelling a ChatGPT finish with no saved connection opens a fresh attempt", async () => {
  const f = signInFixture();
  const finishReply = await stopFinish(f);
  click(f.ui.getByRole("button", { name: "Cancel" }));
  expect((await f.ui.findByRole("link", { name: "Open sign-in again" })).getAttribute("href")).toBe(
    "https://chatgpt.invalid/authorize?attempt=2",
  );
  finishReply.resolve(refusal(409, "sign_in_expired"));
});

test("cancelling a ChatGPT finish can discover a saved connection without announcing first-time success", async () => {
  const f = signInFixture();
  const finishReply = await stopFinish(f);
  f.listed([chatgpt, anthropic]);
  click(f.ui.getByRole("button", { name: "Cancel" }));
  await f.ui.findByRole("heading", { name: "ChatGPT" });
  expect(f.ui.queryByRole("dialog")).toBeNull();
  expect(f.ui.queryByRole("status")).toBeNull();
  finishReply.resolve(Response.json(chatgpt));
});

test("a stopped ChatGPT finish with an unavailable roster warns that it may have connected", async () => {
  const f = signInFixture();
  const finishReply = await stopFinish(f);
  f.route("GET", list, () => refusal(503, "unavailable"));
  click(f.ui.getByRole("button", { name: "Cancel" }));
  expect((await f.ui.findByRole("alert")).dataset["error"]).toBe("unread");
  await f.ui.findByRole("link", { name: "Open sign-in again" });
  finishReply.resolve(refusal(409, "sign_in_expired"));
});

test("signing in again starts against the saved revision and does not repeat the plan notice", async () => {
  const f = signInFixture(true);
  f.route("POST", finish, () => Response.json({ ...chatgpt, updated_at: "2026-12-20T10:00:00Z" }));
  await open(f, /^ChatGPT/);
  click(f.ui.getByRole("button", { name: "Sign in again" }));
  await toPaste(f);
  await submit(f);
  await f.ui.findByRole("heading", { name: "ChatGPT" });
  expect(f.sent("POST", start)).toEqual([{ replacing: { id: "p3", revision: "2026-12-19T10:00:00Z" } }]);
  expect(f.ui.queryByRole("dialog")).toBeNull();
});

test("a ChatGPT replacement overtaken by another revision shows the re-read provider", async () => {
  const f = signInFixture(true);
  f.route("POST", finish, () => {
    f.listed([{ ...chatgpt, updated_at: "2026-12-20T10:00:00Z" }]);
    return refusal(409, "provider_changed");
  });
  await open(f, /^ChatGPT/);
  click(f.ui.getByRole("button", { name: "Sign in again" }));
  await toPaste(f);
  await submit(f);
  expect((await f.ui.findByRole("alert")).dataset["error"]).toBe("provider_changed");
  expect(f.ui.getByRole("button", { name: "Sign in again" }).isConnected).toBe(true);
});

test("a ChatGPT replacement overtaken by a removal returns to the provider list", async () => {
  const f = signInFixture(true);
  f.route("POST", finish, () => {
    f.listed([anthropic]);
    return refusal(409, "provider_changed");
  });
  await open(f, /^ChatGPT/);
  click(f.ui.getByRole("button", { name: "Sign in again" }));
  await toPaste(f);
  await submit(f);
  expect((await f.ui.findByRole("button", { name: /^Anthropic/ })).dataset["saved"]).toBe("key");
  expect(f.ui.queryByRole("button", { name: "Sign in again" })).toBeNull();
  expect(f.ui.queryByRole("button", { name: /^ChatGPT/ })).toBeNull();
});

test("a refused first ChatGPT sign-in with no saved provider stays in the paste step", async () => {
  const f = signInFixture();
  f.route("POST", finish, () => refusal(409, "provider_changed"));
  await choose(f, /^ChatGPT/);
  await toPaste(f);
  await submit(f);
  expect((await f.ui.findByRole("alert")).dataset["error"]).toBe("provider_changed");
  expect((await f.ui.findByRole("link", { name: "Open sign-in again" })).getAttribute("href")).toBe(
    "https://chatgpt.invalid/authorize?attempt=2",
  );
});
