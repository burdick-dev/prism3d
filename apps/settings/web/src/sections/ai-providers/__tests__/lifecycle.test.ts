import { expect, test } from "bun:test";
import { fireEvent, waitFor } from "@testing-library/dom";
import {
  anthropic,
  button,
  choose,
  click,
  delay,
  edit,
  fixture,
  input,
  key,
  list,
  member,
  ollama,
  open,
  refusal,
} from "./fixture";

test("the profile-less API state offers sign-in without propagating the parent's unsanitized return query", async () => {
  const f = fixture({ returnUrl: new URL("https://workshop.invalid/settings?community=fixture#ai-providers") });
  f.route("GET", list, () => new Response(null, { status: 401 }));
  f.mount();
  const signIn = await f.ui.findByRole("button", { name: "Sign in" });
  expect(f.navigations).toEqual([]);
  click(signIn);
  expect(f.navigations).toEqual(["/login?next=%2Fsettings%23ai-providers"]);
});

test("a Supervisor ingress refusal does not offer the standalone workshop sign-in", async () => {
  const f = fixture({ ingressPath: "/api/hassio_ingress/fixture" });
  f.listed();
  f.route("POST", list, () => refusal(401, "signed_out"));
  f.mount();
  await choose(f, /^Anthropic/);
  click(f.ui.getByRole("button", { name: "Connect" }));
  expect((await f.ui.findByRole("alert")).dataset["error"]).toBe("signed_out");
  expect(f.ui.queryByRole("button", { name: "Sign in" })).toBeNull();
  expect(f.navigations).toEqual([]);
});

test("a write refused because the session ended drops the draft and opens local sign-in", async () => {
  const f = fixture();
  f.listed();
  f.route("POST", list, () => refusal(401, "signed_out"));
  f.mount();
  await choose(f, /^Anthropic/);
  edit(f.ui.getByLabelText("API key"), key);
  click(f.ui.getByRole("button", { name: "Connect" }));
  expect((await f.ui.findByRole("alert")).dataset["error"]).toBe("signed_out");
  expect(f.ui.queryByLabelText("API key")).toBeNull();
  expect(f.navigations).toEqual(["/login?next=%2Fsettings"]);
});

test("a hidden category retains an unsaved form and performs no write", async () => {
  const f = fixture();
  f.listed();
  f.mount();
  await choose(f, /^Anthropic/);
  const draft = input(f.ui.getByLabelText("API key"));
  edit(draft, key);
  f.element.hidden = true;
  f.element.settings = { ...f.settings, visible: false };
  await f.element.updateComplete;
  f.element.hidden = false;
  f.element.settings = f.settings;
  await f.element.updateComplete;
  expect(draft.value).toBe(key);
  expect(f.ui.getByLabelText("API key") === draft).toBe(true);
  expect(f.sent("POST", list)).toEqual([]);
});

test("a hidden category suspends, then restores, the open confirmation dialog", async () => {
  const f = fixture();
  f.listed([anthropic]);
  f.mount();
  await open(f, /^Anthropic/);
  click(f.ui.getByRole("button", { name: "Remove provider" }));
  const dialog = await f.ui.findByRole("alertdialog");
  expect(dialog.hasAttribute("open")).toBe(true);
  f.element.hidden = true;
  f.element.settings = { ...f.settings, visible: false };
  await f.element.updateComplete;
  expect(dialog.hasAttribute("open")).toBe(false);
  f.element.hidden = false;
  f.element.settings = f.settings;
  await f.element.updateComplete;
  expect(dialog.hasAttribute("open")).toBe(true);
  fireEvent(dialog, new Event("cancel", { cancelable: true }));
  await f.element.updateComplete;
  expect(f.ui.queryByRole("alertdialog") === null).toBe(true);
  expect(f.sent("DELETE", `${list}/${anthropic.id}`)).toEqual([]);
});

test("switching profile drops an in-flight check and ignores a late prior-profile response", async () => {
  const f = fixture();
  f.listed();
  const save = delay();
  const started = Promise.withResolvers<void>();
  f.route("POST", list, () => {
    started.resolve();
    return save.promise;
  });
  f.mount();
  await choose(f, /^Anthropic/);
  edit(f.ui.getByLabelText("API key"), key);
  click(f.ui.getByRole("button", { name: "Connect" }));
  await started.promise;
  f.listed([ollama]);
  f.runtime.setSession(member);
  f.element.settings = { ...f.settings, session: member };
  const row = await f.ui.findByRole("button", { name: /^OpenAI-compatible/ });
  save.resolve(Response.json(anthropic, { status: 201 }));
  await new Promise<void>((resolve) => setImmediate(resolve));
  expect(row.isConnected).toBe(true);
  expect(f.ui.queryByRole("button", { name: /^Anthropic/ })).toBeNull();
  expect(f.ui.queryByLabelText("API key")).toBeNull();
});

test("refreshing before opening the chooser prevents opening an old row and enables a newly absent native kind", async () => {
  const f = fixture();
  f.listed([anthropic]);
  f.mount();
  const row = await f.ui.findByRole("button", { name: /^Anthropic/ });
  const reread = delay();
  f.route("GET", list, () => reread.promise);
  click(f.ui.getByRole("button", { name: "Add a provider" }));
  await waitFor(() => expect(button(row).disabled).toBe(true));
  f.listed();
  reread.resolve(Response.json({ providers: [], keeps_keys: true }));
  await f.ui.findByRole("list", { name: "Provider kinds" });
  expect(button(f.ui.getByRole("button", { name: /^Anthropic/ })).disabled).toBe(false);
});
