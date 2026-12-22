import { expect, test } from "bun:test";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { type Access, AccessContext } from "../../access";
import { Settings } from "../settings";

const path = "/api/printers/recording-policy";
const initial = { threshold: "first_flow", revision: "67156da3-620e-499c-889b-8359d95ddd16" };
const updated = { threshold: "acceptance", revision: "1896056c-abd2-4660-9835-8a297c78f4b4" };
const history = { name: "Print history" };
const threshold = { name: "Record a print at" };

function open(
  routes: Parameters<typeof fakeApi>[0] = {},
  access: Access = { role: "admin", profile: "ada", version: 0 },
) {
  const api = fakeApi({ [`GET ${path}`]: { body: initial }, ...routes });
  window.history.replaceState(null, "", "/settings?category=printers");
  render(
    <AccessContext value={access}>
      <Settings />
    </AccessContext>,
  );
  return { api, user: userEvent.setup() };
}

const selector = () => screen.findByRole<HTMLSelectElement>("combobox", threshold);

test("an Admin can set the workshop threshold for new jobs, using the revision from each save", async () => {
  const pending = Promise.withResolvers<{ body: typeof updated }>();
  const { api, user } = open({ [`PUT ${path}`]: () => pending.promise });
  const choice = await selector();
  const card = within(screen.getByRole("region", history));
  expect(card.getByText("Workshop")).toBeTruthy();
  expect(document.getElementById(choice.getAttribute("aria-describedby") ?? "")).toBe(card.getByText(/new jobs only/i));
  expect(choice.selectedOptions[0]?.textContent).toBe("First filament flow (default)");
  expect(screen.getByRole("link", { name: "Printers", current: "page" })).toBeTruthy();

  await user.selectOptions(choice, "Printer acceptance");
  await waitFor(() => expect(choice.disabled).toBe(true));
  pending.resolve({ body: updated });
  await waitFor(() => expect(choice.disabled).toBe(false));
  expect(choice.value).toBe("acceptance");
  api.route(`PUT ${path}`, { body: { ...initial, threshold: "completion" } });
  await user.selectOptions(choice, "Successful completion");
  await waitFor(() => expect(choice.value).toBe("completion"));
  expect(api.sent("PUT", path).map(({ body }) => body)).toEqual([
    { ...initial, threshold: "acceptance" },
    { ...updated, threshold: "completion" },
  ]);
});

test("a stale change reloads the current threshold without replaying the edit", async () => {
  const { api, user } = open({ [`PUT ${path}`]: { status: 409 } });
  const choice = await selector();
  api.route(`GET ${path}`, { body: updated });
  await user.selectOptions(choice, "Successful completion");
  const card = within(screen.getByRole("region", history));
  expect((await card.findByRole("alert")).getAttribute("data-error")).toBe("changed");
  expect(choice.value).toBe("acceptance");
  expect(api.sent("PUT", path)).toHaveLength(1);

  api.route(`PUT ${path}`, { body: initial });
  await user.selectOptions(choice, "First filament flow (default)");
  await waitFor(() => expect(card.queryByRole("alert")).toBeNull());
  expect(choice.value).toBe("first_flow");
  expect(api.sent("PUT", path).at(-1)?.body).toEqual({ ...updated, threshold: "first_flow" });
});

test("a failed conflict refresh blocks stale edits until a successful retry", async () => {
  const { api, user } = open({ [`PUT ${path}`]: { status: 409 } });
  const choice = await selector();
  api.route(`GET ${path}`, { status: 503 });
  await user.selectOptions(choice, "Successful completion");
  const card = within(screen.getByRole("region", history));
  const retry = await card.findByRole("button", { name: "Try again" });
  expect(choice.disabled).toBe(true);
  api.route(`GET ${path}`, { body: updated });
  await user.click(retry);
  await waitFor(() => expect(choice.disabled).toBe(false));
  expect(choice.value).toBe("acceptance");
});

test("a failed save leaves the confirmed value selected and allows another edit", async () => {
  const { api, user } = open({ [`PUT ${path}`]: { status: 503 } });
  const choice = await selector();
  await user.selectOptions(choice, "Printer acceptance");
  const card = within(screen.getByRole("region", history));
  expect((await card.findByRole("alert")).getAttribute("data-error")).toBe("save_failed");
  expect(choice.value).toBe("first_flow");
  api.route(`PUT ${path}`, { body: updated });
  await user.selectOptions(choice, "Printer acceptance");
  await waitFor(() => expect(choice.value).toBe("acceptance"));
  expect(card.queryByRole("alert")).toBeNull();
});

test.each([{ status: 503 }, { body: { ...initial, threshold: "heating" } }, { body: { ...initial, revision: "bad" } }])(
  "an unreadable recording policy offers retry instead of an editable default: %p",
  async (reply) => {
    const { api, user } = open({ [`GET ${path}`]: reply });
    const card = within(await screen.findByRole("region", history));
    expect((await card.findByRole("alert")).getAttribute("data-error")).toBe("read_failed");
    expect(card.queryByRole("combobox")).toBeNull();
    api.route(`GET ${path}`, { body: updated });
    await user.click(card.getByRole("button", { name: "Try again" }));
    expect((await selector()).value).toBe("acceptance");
  },
);

test.each([{ role: "guest" }, { role: "member", profile: "bob", version: 0, printer_ids: null }] as const)(
  "a $role cannot read or edit the workshop recording policy",
  async (access) => {
    const { api } = open(
      { "GET /api/printers/display-preference": { body: { default_view: "cards", profile_scope: "bob" } } },
      access,
    );
    await screen.findByRole("button", { name: "Default view: Cards" });
    expect(screen.queryByRole("region", history)).toBeNull();
    expect(api.sent("GET", path)).toHaveLength(0);
  },
);

test.each([403, 404])("a forbidden or absent recording policy (%i) does not keep Printers open", async (status) => {
  open({ [`GET ${path}`]: { status } });
  await screen.findByText("Printers settings are not available here.");
  expect(screen.queryByRole("link", { name: "Printers" })).toBeNull();
});

test("an expired Admin session returns to Printers after sign-in", async () => {
  const { api } = open({ [`GET ${path}`]: { status: 401 } });
  await waitFor(() => expect(api.navigations()).toEqual(["/login?next=%2Fsettings%3Fcategory%3Dprinters"]));
});

test("losing Admin access during a save removes the policy", async () => {
  const { user } = open({ [`PUT ${path}`]: { status: 403 } });
  await user.selectOptions(await selector(), "Printer acceptance");
  await screen.findByText("Printers settings are not available here.");
});
