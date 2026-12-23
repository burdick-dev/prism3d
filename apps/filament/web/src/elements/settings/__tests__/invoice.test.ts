import { afterEach, expect, test } from "bun:test";
import type { Mutation } from "@prism3d/shared/runtime";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import {
  card,
  choices,
  click,
  findButton,
  heading,
  member,
  modelPath,
  mount,
  providers,
  reset,
  status,
} from "./fixture";

afterEach(reset);

const cloud = { id: "cloud", kind: "anthropic", address: null, shared: false, updated_at: "2026-12-14T12:00:00Z" };
const local = {
  id: "local",
  kind: "openai_compatible",
  address: "http://models.invalid/v1",
  shared: true,
  updated_at: cloud.updated_at,
};
const providerRoster = () => Response.json({ providers: [cloud, local], keeps_keys: true });
const cloudModel = { id: "cloud-vision", name: "Cloud vision" };
const localModel = { id: "local-vision", name: "Local vision" };
const on = ({ kind, address, shared, id }: typeof cloud | typeof local, model: string) => ({
  kind,
  address,
  shared,
  provider: id,
  model,
});

test("model settings read nothing while hidden; the colocated management link navigates to General", async () => {
  const { change, sent, navigations } = mount({ session: member, invoiceAi: true, visible: false });
  await waitFor(() => expect(screen.queryByRole("region", { name: "Invoice reading" })).toBeNull());
  expect(sent).toEqual([]);
  await change({ visible: true });
  await heading("No provider you can use");
  expect(screen.queryByRole("button", { name: "Choose a model" })).toBeNull();
  const connect = screen.getByRole("link", { name: "Connect a provider" });
  expect(connect.getAttribute("href")).toBe("/settings#ai-providers");
  fireEvent.click(connect, { ctrlKey: true });
  expect(navigations).toEqual([]);
  fireEvent.click(connect);
  expect(navigations).toEqual(["/settings#ai-providers"]);
  expect(sent.map(({ url }) => url).sort()).toEqual([choices, providers].sort());
});

test("offers both providers, saves a preferred model and restores the draft chooser after leaving Filament", async () => {
  const { change, requests } = mount(
    { session: member, invoiceAi: true },
    {
      [`GET ${providers}`]: providerRoster,
      [`GET ${modelPath(cloud.id)}`]: () => Response.json({ models: [cloudModel] }),
      [`GET ${modelPath(local.id)}`]: () => Response.json({ models: [localModel] }),
      [`PUT ${choices}`]: () => Response.json({ preferred: on(local, localModel.id), backup: null }),
    },
  );
  await heading("No model chosen");
  expect((await findButton(/^Backup model/)).disabled).toBe(true);
  click("Choose a model");
  await heading("Models from your providers");
  await change({ visible: false });
  await change({ visible: true });
  await heading("Models from your providers");
  expect(screen.queryByRole("button", { name: /^No preferred model/ })).toBeNull();
  expect(requests("PUT", choices)).toHaveLength(0);
  const shared = screen.getByRole("region", { name: /OpenAI-compatible/ });
  expect(
    within(screen.getByRole("region", { name: "Anthropic" })).getByRole("button", { name: /^Cloud vision/ }),
  ).not.toBeNull();
  fireEvent.click(within(shared).getByRole("button", { name: /^Local vision/ }));
  const chosen = within(await screen.findByRole("list", { name: "Invoice models" }));
  expect(chosen.getByRole("button", { name: /^Preferred model/ }).getAttribute("data-chosen")).toBe(localModel.id);
  expect(chosen.getByRole("button", { name: /^Backup model/ }).getAttribute("data-chosen")).toBe("none");
  expect(requests("PUT", choices).map(({ body }) => body)).toEqual([
    { preferred: { provider: local.id, model: localModel.id } },
  ]);
});

test("a roster mutation in General refreshes the same resource in the open invoice card", async () => {
  const { runtime, routes, requests } = mount({ session: member, invoiceAi: true });
  await heading("No provider you can use");
  routes.set(`GET ${providers}`, providerRoster);
  const generalMutation: Mutation<null, null> = {
    owner: { id: "host" },
    record: () => ["ai", "providers", cloud.id],
    async write() {
      return null;
    },
    effects: (_, _input, cache) => cache.invalidate(["ai", "providers"]),
  };
  await runtime.mutate(generalMutation, null);
  await heading("No model chosen");
  expect(requests("GET", providers)).toHaveLength(2);
});

test("keeps provider refusals separate from retryable discovery and keeps a failed save in the chooser", async () => {
  const pending = Promise.withResolvers<Response>();
  const { routes, requests } = mount(
    { session: member, invoiceAi: true },
    {
      [`GET ${choices}`]: () => Response.json({ preferred: on(cloud, cloudModel.id), backup: null }),
      [`GET ${providers}`]: providerRoster,
      [`GET ${modelPath(cloud.id)}`]: () => Response.json({ code: "key_refused" }, { status: 502 }),
      [`GET ${modelPath(local.id)}`]: () => status(502),
      [`PUT ${choices}`]: () => pending.promise,
    },
  );
  fireEvent.click(await findButton("Add a backup model"));
  await heading("Models from your providers");
  const refused = screen.getByRole("region", { name: "Anthropic" });
  expect(refused.getAttribute("data-unlisted")).toBe("key_refused");
  expect(
    within(refused)
      .getByRole("link", { name: /^Manage provider/ })
      .getAttribute("href"),
  ).toBe("/settings#ai-providers");
  routes.set(`GET ${modelPath(local.id)}`, () => Response.json({ models: [localModel] }));
  click(/^Try again/);
  fireEvent.click(await findButton(/^Local vision/));
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>("button", { name: "Cancel" }).disabled).toBe(true));
  pending.resolve(Response.json({ error: "Choose a different backup model." }, { status: 422 }));
  const notice = await card("Invoice reading").findByRole("alert");
  expect(notice.textContent).toBe("Choose a different backup model.");
  expect(requests("PUT", choices).map(({ body }) => body)).toEqual([
    { backup: { provider: local.id, model: localModel.id } },
  ]);
  click("Cancel");
  await findButton("Add a backup model");
});

test("prohibits the other role's model, explains a missing model, and sends a partial update when promoting the backup", async () => {
  const unavailable = "older-model";
  const { requests } = mount(
    { session: member, invoiceAi: true },
    {
      [`GET ${choices}`]: () => Response.json({ preferred: on(cloud, unavailable), backup: on(local, localModel.id) }),
      [`GET ${providers}`]: providerRoster,
      [`GET ${modelPath(cloud.id)}`]: () => Response.json({ models: [cloudModel] }),
      [`GET ${modelPath(local.id)}`]: () => Response.json({ models: [localModel] }),
      [`PUT ${choices}`]: () => Response.json({ preferred: on(local, localModel.id), backup: null }),
    },
  );
  fireEvent.click(await findButton(/Preferred model.*no longer lists/));
  await heading("Models from your providers");
  const localChoice = await findButton(/^Local vision/);
  expect([localChoice.disabled, localChoice.dataset["taken"]]).toEqual([true, "backup"]);
  const clear = await findButton(/^No preferred model/);
  expect(clear.getAttribute("data-promotes")).toBe(localModel.name);
  fireEvent.click(clear);
  await findButton("Add a backup model");
  expect(requests("PUT", choices).map(({ body }) => body)).toEqual([{ preferred: null }]);
});

test("the backup chooser marks its current model and disables the preferred one", async () => {
  mount(
    { session: member, invoiceAi: true },
    {
      [`GET ${choices}`]: () =>
        Response.json({ preferred: on(cloud, cloudModel.id), backup: on(local, localModel.id) }),
      [`GET ${providers}`]: providerRoster,
      [`GET ${modelPath(cloud.id)}`]: () => Response.json({ models: [cloudModel] }),
      [`GET ${modelPath(local.id)}`]: () => Response.json({ models: [localModel] }),
    },
  );
  fireEvent.click(await findButton(/^Backup model/));
  const preferred = await findButton(/^Cloud vision/);
  expect([preferred.disabled, preferred.dataset["taken"]]).toEqual([true, "preferred"]);
  expect(await screen.findByRole("button", { name: /^Local vision/, current: true })).not.toBeNull();
  expect((await findButton(/^No backup/)).getAttribute("data-promotes")).toBeNull();
});

test.each([
  ["missing", localModel.id, "uses_backup"],
  [cloudModel.id, "missing", "no_backup"],
  ["missing", "", "ai_unavailable"],
  ["missing", "missing", "ai_unavailable"],
] as const)("invoice fallback with preferred %s and backup %s reports %s", async (preferred, backup, consequence) => {
  mount(
    { session: member, invoiceAi: true },
    {
      [`GET ${choices}`]: () =>
        Response.json({ preferred: on(cloud, preferred), backup: backup ? on(local, backup) : null }),
      [`GET ${providers}`]: providerRoster,
      [`GET ${modelPath(cloud.id)}`]: () => Response.json({ models: [cloudModel] }),
      [`GET ${modelPath(local.id)}`]: () => Response.json({ models: [localModel] }),
    },
  );
  const models = within(await screen.findByRole("region", { name: "Invoice reading" }));
  await waitFor(() => {
    const advice = models.getByRole("status");
    expect(advice.dataset["consequence"]).toBe(consequence);
    expect(advice.textContent?.trim()).not.toBe("");
  });
  expect((await findButton(backup ? "Remove backup" : "Add a backup model")).disabled).toBe(false);
});

test("restores a retryable invoice read; an expired profile has the sign-in state without a scope", async () => {
  const { routes } = mount(
    { session: member, invoiceAi: true },
    {
      [`GET ${choices}`]: () => status(500),
    },
  );
  await heading("Model for reading invoices");
  await card("Invoice reading").findByRole("alert");
  routes.set(`GET ${choices}`, () => status(401));
  click("Retry");
  await heading("Sign in to choose a model");
  expect(screen.queryByText("Your profile")).toBeNull();
  expect(screen.getByRole("link", { name: "Sign in" }).getAttribute("href")).toBe(
    "/login?next=%2Fsettings%3Fcategory%3Dfilament",
  );
});

test("removing an unavailable backup changes only the backup and leaves the preferred choice in place", async () => {
  const preferred = on(cloud, cloudModel.id);
  const { requests } = mount(
    { session: member, invoiceAi: true },
    {
      [`GET ${choices}`]: () => Response.json({ preferred, backup: on(local, "missing") }),
      [`GET ${providers}`]: providerRoster,
      [`GET ${modelPath(cloud.id)}`]: () => Response.json({ models: [cloudModel] }),
      [`GET ${modelPath(local.id)}`]: () => Response.json({ models: [localModel] }),
      [`PUT ${choices}`]: () => Response.json({ preferred, backup: null }),
    },
  );
  await findButton(/Backup model.*no longer lists/);
  click("Remove backup");
  await findButton("Add a backup model");
  expect(requests("PUT", choices).map(({ body }) => body)).toEqual([{ backup: null }]);
  expect((await findButton(/^Preferred model/)).getAttribute("data-chosen")).toBe(cloudModel.id);
});

test.each([
  [404, "", "gone"],
  [409, "", "settings_key"],
  [502, "sign_in_again", "sign_in_again"],
] as const)(
  "provider refusal %i %s points to General instead of retrying the same read",
  async (http, code, reason) => {
    mount(
      { session: member, invoiceAi: true },
      {
        [`GET ${providers}`]: providerRoster,
        [`GET ${modelPath(cloud.id)}`]: () => Response.json({ code }, { status: http }),
        [`GET ${modelPath(local.id)}`]: () => Response.json({ models: [localModel] }),
      },
    );
    fireEvent.click(await findButton("Choose a model"));
    await heading("Models from your providers");
    const refused = within(screen.getByRole("region", { name: "Anthropic" }));
    expect(screen.getByRole("region", { name: "Anthropic" }).getAttribute("data-unlisted")).toBe(reason);
    expect(refused.getByRole("link", { name: /^Manage provider/ }).getAttribute("href")).toBe("/settings#ai-providers");
    expect(refused.queryByRole("button", { name: /^Try again/ })).toBeNull();
    expect((await findButton(/^Local vision/)).disabled).toBe(false);
  },
);

test("a malformed provider roster is not an empty roster and can be reread", async () => {
  const { routes } = mount(
    { session: member, invoiceAi: true },
    {
      [`GET ${providers}`]: () => Response.json({ providers: {}, keeps_keys: true }),
    },
  );
  await heading("Model for reading invoices");
  await card("Invoice reading").findByRole("alert");
  expect(screen.queryByRole("heading", { name: "No provider you can use" })).toBeNull();
  routes.set(`GET ${providers}`, providerRoster);
  click("Retry");
  await heading("No model chosen");
});
