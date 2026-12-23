import { expect, test } from "bun:test";
import type { Resource } from "@prism3d/shared/runtime";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { type Providers, read } from "../responses";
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

const editPath = `${list}/${ollama.id}`;
const moved = { ...ollama, address: "http://studio.local:1234/v1", updated_at: "2026-12-19T11:00:00Z" };

test("Members can see but cannot manage the workshop's shared provider", async () => {
  const f = fixture({ session: member });
  f.listed([ollama]);
  f.mount();
  expect((await f.ui.findByRole("button", { name: /^OpenAI-compatible/ })).dataset["saved"]).toBe("shared");
  await open(f, /^OpenAI-compatible/);
  expect(f.ui.queryByRole("button", { name: "Remove provider" })).toBeNull();
  expect(f.ui.queryByRole("button", { name: "Edit connection" })).toBeNull();
});

test("opening a saved provider does not show its key or claim a new check", async () => {
  const f = fixture();
  f.route("GET", list, () => Response.json({ providers: [{ ...anthropic, key }], keeps_keys: true }));
  f.mount();
  expect((await f.ui.findByRole("button", { name: /^Anthropic/ })).dataset["saved"]).toBe("key");
  await open(f, /^Anthropic/);
  expect(f.ui.queryByRole("status")).toBeNull();
  expect(f.ui.queryByLabelText("API key")).toBeNull();
  expect(f.element.textContent).not.toContain(key);
});

test("an untouched edit field keeps the saved key and confirmed host using the saved revision, not the kind", async () => {
  const f = fixture();
  const personal = { ...ollama, shared: false, has_key: true };
  f.listed([personal]);
  f.route("PUT", editPath, () => Response.json(personal));
  f.mount();
  await open(f, /^OpenAI-compatible/);
  expect(f.ui.queryByRole("status")).toBeNull();
  click(f.ui.getByRole("button", { name: "Edit connection" }));
  expect(input(await f.ui.findByLabelText("API key (optional)")).value).toBe("");
  click(f.ui.getByRole("button", { name: "Check and save" }));
  await f.ui.findByRole("status");
  expect(f.sent("PUT", editPath)).toEqual([
    { address: personal.address, confirmed_host: "ollama:11434", revision: personal.updated_at },
  ]);
});

test("a new address does not carry the previous host confirmation and failed edits can be cancelled", async () => {
  const f = fixture();
  f.listed([ollama]);
  f.route("PUT", editPath, () => refusal(409, "confirm_host"));
  f.mount();
  await open(f, /^OpenAI-compatible/);
  click(f.ui.getByRole("button", { name: "Edit connection" }));
  edit(await f.ui.findByLabelText("Address"), "http://studio.local:1234/v1");
  click(f.ui.getByRole("button", { name: "Check and save" }));
  await f.ui.findByRole("heading", { name: "Allow this address?" });
  expect(f.sent("PUT", editPath)).toEqual([{ address: "http://studio.local:1234/v1", revision: ollama.updated_at }]);
  click(f.ui.getByRole("button", { name: "Cancel" }));
  await f.ui.findByRole("button", { name: "Check and save" });
  click(f.ui.getByRole("button", { name: "Cancel" }));
  await f.ui.findByRole("heading", { name: `OpenAI-compatible · ${ollama.address}` });
});

test("Members can add and edit a keyless public provider; the host decides its scope", async () => {
  const f = fixture({ session: member });
  f.listed();
  const personal = { ...ollama, address: "https://models.invalid/v1", shared: false, confirmed_host: null };
  f.route("POST", list, () => Response.json(personal, { status: 201 }));
  f.route("PUT", editPath, () => Response.json(personal));
  f.mount();
  await choose(f, /^OpenAI-compatible/);
  edit(f.ui.getByLabelText("Address"), personal.address);
  click(f.ui.getByRole("button", { name: "Connect" }));
  click(await f.ui.findByRole("button", { name: "Edit connection" }));
  click(await f.ui.findByRole("button", { name: "Check and save" }));
  await f.ui.findByRole("heading", { name: "OpenAI-compatible · https://models.invalid/v1" });
  expect(f.sent("PUT", editPath)).toEqual([{ address: "https://models.invalid/v1", revision: personal.updated_at }]);
});

test("a refused shared-provider scope change keeps the saved connection unchanged", async () => {
  const f = fixture();
  f.listed([ollama]);
  f.route("PUT", editPath, () => refusal(409, "scope_changed"));
  f.mount();
  await open(f, /^OpenAI-compatible/);
  click(f.ui.getByRole("button", { name: "Edit connection" }));
  edit(await f.ui.findByLabelText("API key (optional)"), key);
  click(f.ui.getByRole("button", { name: "Check and save" }));
  expect((await f.ui.findByRole("alert")).dataset["error"]).toBe("scope_changed");
  click(f.ui.getByRole("button", { name: "Cancel" }));
  click(await f.ui.findByRole("button", { name: "Done" }));
  expect((await f.ui.findByRole("button", { name: /^OpenAI-compatible/ })).dataset["saved"]).toBe("shared");
});

test("a stopped edit stays busy during reconciliation and shows a provider saved meanwhile without claiming a check", async () => {
  const f = fixture();
  f.listed([ollama]);
  const save = delay();
  const reread = delay();
  const started = Promise.withResolvers<void>();
  const reconciling = Promise.withResolvers<void>();
  f.route("PUT", editPath, () => {
    started.resolve();
    return save.promise;
  });
  f.mount();
  await open(f, /^OpenAI-compatible/);
  click(f.ui.getByRole("button", { name: "Edit connection" }));
  click(await f.ui.findByRole("button", { name: "Check and save" }));
  await started.promise;
  f.route("GET", list, () => {
    reconciling.resolve();
    return reread.promise;
  });
  click(await f.ui.findByRole("button", { name: "Cancel" }));
  await reconciling.promise;
  expect(f.ui.getByRole("status").dataset["state"]).toBe("checking_change");
  expect(f.ui.queryByRole("button", { name: "Check and save" })).toBeNull();
  f.listed([moved]);
  reread.resolve(Response.json({ providers: [moved], keeps_keys: true }));
  save.resolve(Response.json(moved));
  await f.ui.findByRole("heading", { name: `OpenAI-compatible · ${moved.address}` });
  expect(f.element.querySelector('[data-state="checked"]')).toBeNull();
});

test("an unreadable list after cancelling keeps the last list with a warning and can recover", async () => {
  const f = fixture();
  f.listed([ollama]);
  const save = delay();
  f.route("POST", list, () => save.promise);
  f.mount();
  await choose(f, /^Anthropic/);
  click(f.ui.getByRole("button", { name: "Connect" }));
  await f.ui.findByRole("status");
  f.route("GET", list, () => new Response(null, { status: 503 }));
  click(f.ui.getByRole("button", { name: "Cancel" }));
  expect((await f.ui.findByRole("alert")).dataset["error"]).toBe("unread");
  expect(f.ui.getByRole("button", { name: /^OpenAI-compatible/ }).dataset["saved"]).toBe("shared");
  f.listed([ollama, anthropic]);
  await waitFor(() => expect(button(f.ui.getByRole("button", { name: "Read again" })).disabled).toBe(false));
  click(f.ui.getByRole("button", { name: "Read again" }));
  await f.ui.findByRole("button", { name: /^Anthropic/ });
  await waitFor(() => expect(f.ui.queryByRole("alert") === null).toBe(true));
  save.resolve(refusal(503, "unavailable"));
});

test("a concurrent edit keeps the draft and uses the newly read revision on retry", async () => {
  const f = fixture();
  f.listed([ollama]);
  f.route("PUT", editPath, () => refusal(409, "provider_changed"));
  f.mount();
  await open(f, /^OpenAI-compatible/);
  click(f.ui.getByRole("button", { name: "Edit connection" }));
  edit(await f.ui.findByLabelText("API key (optional)"), key);
  f.listed([moved]);
  click(f.ui.getByRole("button", { name: "Check and save" }));
  expect((await f.ui.findByRole("alert")).dataset["error"]).toBe("provider_changed");
  expect(input(f.ui.getByLabelText("API key (optional)")).value).toBe(key);
  f.route("PUT", editPath, () => Response.json(moved));
  click(f.ui.getByRole("button", { name: "Check and save" }));
  await f.ui.findByRole("heading", { name: `OpenAI-compatible · ${moved.address}` });
  expect(f.sent("PUT", editPath).at(-1)).toEqual({ address: ollama.address, revision: moved.updated_at, key });
});

test("a concurrent deletion sends a refused edit back to the refreshed list", async () => {
  const f = fixture();
  f.listed([ollama]);
  f.route("PUT", editPath, () => refusal(409, "provider_changed"));
  f.mount();
  await open(f, /^OpenAI-compatible/);
  click(f.ui.getByRole("button", { name: "Edit connection" }));
  f.listed();
  click(await f.ui.findByRole("button", { name: "Check and save" }));
  await f.ui.findByRole("button", { name: "Add a provider" });
  expect(f.ui.queryByRole("list", { name: "Connected providers" })).toBeNull();
});

test("an unreadable roster after an edit conflict keeps the draft for a fresh revision", async () => {
  const f = fixture();
  f.listed([ollama]);
  f.route("PUT", editPath, () => refusal(409, "provider_changed"));
  f.mount();
  await open(f, /^OpenAI-compatible/);
  click(f.ui.getByRole("button", { name: "Edit connection" }));
  edit(await f.ui.findByLabelText("API key (optional)"), key);
  f.route("GET", list, () => refusal(503, "unavailable"));
  click(f.ui.getByRole("button", { name: "Check and save" }));
  expect((await f.ui.findByRole("alert")).dataset["error"]).toBe("unread");
  expect(input(f.ui.getByLabelText("API key (optional)")).value).toBe(key);
  f.listed([moved]);
  click(f.ui.getByRole("button", { name: "Check and save" }));
  await waitFor(() => expect(f.ui.queryByRole("alert")?.dataset["error"]).toBe("provider_changed"));
  expect(input(f.ui.getByLabelText("API key (optional)")).value).toBe(key);
  f.route("PUT", editPath, () => Response.json(moved));
  click(f.ui.getByRole("button", { name: "Check and save" }));
  await f.ui.findByRole("heading", { name: `OpenAI-compatible · ${moved.address}` });
  expect(f.sent("PUT", editPath).at(-1)).toEqual({ address: ollama.address, revision: moved.updated_at, key });
});

test("a failed background refresh after a successful check leaves the cached roster with an explicit retry", async () => {
  const f = fixture();
  f.listed([ollama]);
  f.route("POST", list, () => {
    f.route("GET", list, () => refusal(503, "unavailable"));
    return Response.json(anthropic, { status: 201 });
  });
  f.mount();
  await choose(f, /^Anthropic/);
  click(f.ui.getByRole("button", { name: "Connect" }));
  click(await f.ui.findByRole("button", { name: "Done" }));
  expect((await f.ui.findByRole("alert")).dataset["error"]).toBe("list_stale");
  expect(f.ui.getByRole("button", { name: /^OpenAI-compatible/ }).dataset["saved"]).toBe("shared");
  f.listed([ollama, anthropic]);
  click(f.ui.getByRole("button", { name: "Read again" }));
  expect((await f.ui.findByRole("button", { name: /^Anthropic/ })).dataset["saved"]).toBe("key");
  await waitFor(() => expect(f.ui.queryByRole("alert") === null).toBe(true));
});

test("removal failure stays inside the dialog, and a later confirmed removal refreshes Filament's shared query", async () => {
  const f = fixture();
  f.listed([ollama, anthropic]);
  f.route("DELETE", editPath, () => refusal(500, "remove_failed"));
  const roster: string[][] = [];
  let chosen: string | null = "p2";
  const invoiceChoices: (string | null)[] = [];
  // Stand-in for a second app independently using the documented owner/key.
  const invoice: Resource<Providers> = {
    owner: { id: "host" },
    key: ["ai", "providers"],
    read,
  };
  f.mount();
  await open(f, /^OpenAI-compatible/);
  const other = f.runtime.watch(invoice, (value) => {
    if (value.status === "ready") roster.push(value.data.providers.map(({ id }) => id));
  });
  const choices = f.runtime.watch(
    {
      owner: { id: "host" },
      key: ["ai", "models", "invoice"],
      read: async () => ({ preferred: chosen }),
    },
    (value) => {
      if (value.status === "ready") invoiceChoices.push(value.data.preferred);
    },
  );
  click(f.ui.getByRole("button", { name: "Remove provider" }));
  const confirmation = await f.ui.findByRole("alertdialog");
  const descriptionId = confirmation.getAttribute("aria-describedby");
  const description = descriptionId ? f.doc.getElementById(descriptionId) : null;
  expect(description?.dataset["warning"]).toBe("remove_shared_service");
  expect(description?.textContent?.trim().length ?? 0).toBeGreaterThan(0);
  const dialog = within(confirmation);
  expect(f.sent("DELETE", editPath)).toEqual([]);
  click(dialog.getByRole("button", { name: "Remove provider" }));
  expect((await dialog.findByRole("alert")).dataset["error"]).toBe("remove_failed");
  f.route("DELETE", editPath, () => {
    f.listed([anthropic]);
    chosen = null;
    return new Response(null, { status: 204 });
  });
  click(dialog.getByRole("button", { name: "Remove provider" }));
  await f.ui.findByRole("button", { name: "Add a provider" });
  await waitFor(() => expect(roster).toEqual([["p2", "p1"], ["p1"]]));
  await waitFor(() => expect(invoiceChoices).toEqual(["p2", null]));
  expect(f.ui.queryByRole("button", { name: /^OpenAI-compatible/ })).toBeNull();
  other.unsubscribe();
  choices.unsubscribe();
});

test("a pending removal cannot be dismissed and an already removed provider is treated as gone", async () => {
  const f = fixture();
  f.listed([ollama]);
  const removal = delay();
  f.route("DELETE", editPath, () => removal.promise);
  f.mount();
  await open(f, /^OpenAI-compatible/);
  click(f.ui.getByRole("button", { name: "Remove provider" }));
  const dialog = await f.ui.findByRole("alertdialog");
  const actions = within(dialog);
  click(actions.getByRole("button", { name: "Remove provider" }));
  expect(button(await actions.findByRole("button", { name: "Removing…" })).disabled).toBe(true);
  click(actions.getByRole("button", { name: "Cancel" }));
  fireEvent(dialog, new Event("cancel", { cancelable: true }));
  expect(f.ui.getByRole("alertdialog")).toBe(dialog);
  f.listed();
  removal.resolve(new Response(null, { status: 404 }));
  await f.ui.findByRole("button", { name: "Add a provider" });
  expect(f.ui.queryByRole("alertdialog")).toBeNull();
});
