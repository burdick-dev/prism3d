import { expect, test } from "bun:test";
import { waitFor, within } from "@testing-library/dom";
import { anthropic, choose, click, delay, edit, fixture, input, key, list, member, ollama, refusal } from "./fixture";

test("registers the General anchor in light DOM and shows loading before the empty list", async () => {
  const f = fixture();
  const answer = delay();
  f.route("GET", list, () => answer.promise);
  f.mount();
  const region = await f.ui.findByRole("region", { name: "AI providers" });
  expect([region.id, region.tabIndex, f.element.shadowRoot]).toEqual(["ai-providers", -1, null]);
  expect(f.ui.getByRole("status").closest("section")).toBe(region);
  answer.resolve(Response.json({ providers: [], keeps_keys: false }));
  await f.ui.findByRole("button", { name: "Add a provider" });
  expect(f.ui.queryByRole("list", { name: "Connected providers" })).toBeNull();
  expect(region.querySelector("[data-warning]")?.getAttribute("data-warning")).toBe("no_settings_key");
  expect(f.availability).toEqual([true]);
});

test("does not request or expose providers when invoice AI is unavailable", async () => {
  const f = fixture({ invoiceAi: false });
  f.mount();
  await f.element.updateComplete;
  expect(f.ui.queryByRole("region", { name: "AI providers" })).toBeNull();
  expect(f.calls).toEqual([]);
  expect(f.availability).toEqual([false]);
});

test("an invalid or failed list can be read again", async () => {
  const f = fixture();
  f.route("GET", list, () => Response.json({ providers: ["not a provider"], keeps_keys: true }));
  f.mount();
  expect((await f.ui.findByRole("alert")).dataset["error"]).toBe("read_failed");
  f.listed([anthropic]);
  click(f.ui.getByRole("button", { name: "Retry" }));
  expect((await f.ui.findByRole("button", { name: /^Anthropic/ })).dataset["saved"]).toBe("key");
});

test("the list and native connections use the ingress-prefixed host API with only the kind and new key", async () => {
  const ingress = "/api/hassio_ingress/fixture";
  const f = fixture({ ingressPath: ingress, standaloneFilament: true });
  f.listed();
  const xai = { ...anthropic, kind: "xai" } satisfies typeof anthropic;
  f.route("POST", list, () => {
    f.listed([xai]);
    return Response.json(xai, { status: 201 });
  });
  f.mount();
  await choose(f, /^xAI/);
  edit(f.ui.getByLabelText("API key"), ` ${key} `);
  click(f.ui.getByRole("button", { name: "Connect" }));
  await f.ui.findByRole("heading", { name: "xAI" });
  expect((await f.ui.findByRole("status")).dataset["state"]).toBe("checked");
  expect(f.calls.filter(({ method }) => method === "POST")).toEqual([
    { method: "POST", path: `${ingress}${list}`, body: { kind: "xai", key }, credentials: "same-origin" },
  ]);
  expect(f.unexpected).toEqual([]);
  expect(f.ui.queryByLabelText("API key")).toBeNull();
  click(f.ui.getByRole("button", { name: "Done" }));
  expect((await f.ui.findByRole("button", { name: /^xAI/ })).dataset["saved"]).toBe("key");
});

test("a refused check keeps and redacts the key draft; changing it clears the refusal", async () => {
  const f = fixture();
  f.listed();
  f.route("POST", list, () => refusal(502, "key_refused", `Provider refused ${key}`));
  f.mount();
  await choose(f, /^OpenAI Native/);
  edit(f.ui.getByLabelText("API key"), key);
  click(f.ui.getByRole("button", { name: "Connect" }));
  const alert = await f.ui.findByRole("alert");
  expect(alert.dataset["error"]).toBe("key_refused");
  expect(alert.textContent).not.toContain(key);
  const field = input(f.ui.getByLabelText("API key"));
  expect([field.type, field.value]).toEqual(["password", key]);
  edit(field, "different-fixture-key");
  await waitFor(() => expect(f.ui.queryByRole("alert") === null).toBe(true));
});

test("a dropped network is distinct from a refused check", async () => {
  const f = fixture();
  f.listed();
  f.route("POST", list, () => Promise.reject(new TypeError("fixture dropped the network")));
  f.mount();
  await choose(f, /^Google Gemini/);
  click(f.ui.getByRole("button", { name: "Connect" }));
  expect((await f.ui.findByRole("alert")).dataset["error"]).toBe("unreachable");
});

test("confirmation only sends the local host on the explicit second request", async () => {
  const f = fixture();
  const check = delay();
  f.listed();
  f.route("POST", list, ({ body }) =>
    body && typeof body === "object" && "confirmed_host" in body ? check.promise : refusal(409, "confirm_host"),
  );
  f.mount();
  await choose(f, /^OpenAI-compatible/);
  click(f.ui.getByRole("button", { name: /^Ollama/ }));
  click(f.ui.getByRole("button", { name: "Connect" }));
  await f.ui.findByRole("heading", { name: "Allow this address?" });
  expect(f.sent("POST", list)).toEqual([{ kind: "openai_compatible", address: ollama.address }]);
  click(f.ui.getByRole("button", { name: "Cancel" }));
  expect(input(await f.ui.findByLabelText("Address")).value).toBe("http://ollama:11434/v1");
  click(f.ui.getByRole("button", { name: "Connect" }));
  click(await f.ui.findByRole("button", { name: "Confirm host & connect" }));
  expect((await f.ui.findByRole("status")).dataset["state"]).toBe("checking_new");
  expect(f.ui.queryByRole("button", { name: "Confirm host & connect" })).toBeNull();
  expect(f.sent("POST", list).at(-1)).toEqual({
    kind: "openai_compatible",
    address: ollama.address,
    confirmed_host: "ollama:11434",
  });
  check.resolve(Response.json(ollama, { status: 201 }));
  await f.ui.findByRole("heading", { name: `OpenAI-compatible · ${ollama.address}` });
});

test("Members can confirm a credentialed local host but cannot confirm a keyless shared host", async () => {
  const f = fixture({ session: member });
  f.listed();
  f.route("POST", list, () => refusal(409, "confirm_host"));
  f.mount();
  await choose(f, /^OpenAI-compatible/);
  click(f.ui.getByRole("button", { name: /^Ollama/ }));
  click(f.ui.getByRole("button", { name: "Connect" }));
  await f.ui.findByRole("heading", { name: "Ask an Admin to add this" });
  expect(f.ui.queryByRole("button", { name: "Confirm host & connect" })).toBeNull();
  click(f.ui.getByRole("button", { name: "Cancel" }));
  edit(await f.ui.findByLabelText("API key (optional)"), key);
  click(f.ui.getByRole("button", { name: "Connect" }));
  await f.ui.findByRole("button", { name: "Confirm host & connect" });
  expect(f.sent("POST", list).at(-1)).toEqual({ kind: "openai_compatible", address: ollama.address, key });
  const personal = { ...ollama, shared: false, has_key: true };
  f.route("POST", list, () => {
    f.listed([personal]);
    return Response.json(personal, { status: 201 });
  });
  click(f.ui.getByRole("button", { name: "Confirm host & connect" }));
  await f.ui.findByRole("heading", { name: `OpenAI-compatible · ${ollama.address}` });
  expect(f.sent("POST", list).at(-1)).toEqual({
    kind: "openai_compatible",
    address: ollama.address,
    key,
    confirmed_host: "ollama:11434",
  });
  click(f.ui.getByRole("button", { name: "Done" }));
  expect((await f.ui.findByRole("button", { name: /^OpenAI-compatible/ })).dataset["saved"]).toBe("key");
});

test("a native kind cannot be chosen twice, and compatible connections can", async () => {
  const f = fixture();
  f.listed([anthropic, ollama]);
  f.mount();
  click(await f.ui.findByRole("button", { name: "Add a provider" }));
  const kinds = within(await f.ui.findByRole("list", { name: "Provider kinds" }));
  expect(kinds.getByRole("button", { name: /^Anthropic/ }).dataset["taken"]).toBe("connected");
  expect(kinds.getByRole("button", { name: /^OpenAI-compatible/ }).hasAttribute("disabled")).toBe(false);
});

test("changing provider and then cancelling the chooser discards the draft without checking it", async () => {
  const f = fixture();
  f.listed([ollama]);
  f.mount();
  await choose(f, /^Anthropic/);
  edit(f.ui.getByLabelText("API key"), key);
  click(f.ui.getByRole("button", { name: "Change provider" }));
  await f.ui.findByRole("list", { name: "Provider kinds" });
  click(f.ui.getByRole("button", { name: "Cancel" }));
  const connected = within(await f.ui.findByRole("list", { name: "Connected providers" }));
  expect(connected.getByRole("button", { name: /^OpenAI-compatible/ }).dataset["saved"]).toBe("shared");
  await choose(f, /^Anthropic/);
  expect(input(f.ui.getByLabelText("API key")).value).toBe("");
  expect(f.sent("POST", list)).toEqual([]);
});
