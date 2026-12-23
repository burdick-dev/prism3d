import { afterEach, expect, test } from "bun:test";
import { fireEvent } from "@testing-library/dom";
import {
  archived,
  at,
  click,
  detail,
  dialog,
  enter,
  finishing,
  path,
  purchase,
  remaining,
  replacement,
  screen,
  spool,
  submit,
  waitFor,
  within,
} from "./fixture";

afterEach(() => {
  document.body.replaceChildren();
});

test("a scale reading updates amount left and clears the scale field", async () => {
  const { api } = await detail();
  const form = within(await screen.findByRole("form", { name: "Update weight" }));
  api.route(`POST ${path}/weight`, ({ body }) => {
    expect(body).toEqual({ scale_grams: 770 });
    const updated = { ...spool, remaining_grams: 625 };
    api.route(`GET ${path}`, { body: updated });
    return { body: updated };
  });
  const input = form.getByRole("textbox", { name: "Scale reading, with the spool" });
  await click("Update weight");
  expect(document.activeElement).toBe(input);
  enter("Scale reading, with the spool", "770", form);
  submit("Save", form);
  await waitFor(() => expect(remaining()).toBe("625"));
  await waitFor(() => expect(input).toHaveProperty("value", ""));
});

test("two weights are rejected until one is cleared", async () => {
  await detail();
  const form = within(await screen.findByRole("form", { name: "Update weight" }));
  enter("Scale reading, with the spool", "785", form);
  enter("Or set what is left", "600", form);
  submit("Save", form);
  const alert = await form.findByRole("alert");
  expect(alert.getAttribute("data-error")).toBe("both_weights");
  await screen.findByLabelText("Remaining weight");
  expect(remaining()).toBe("640");
});

test("unknown empty weight only permits entering what is left", async () => {
  await detail({ ...spool, holder: null });
  const form = within(await screen.findByRole("form", { name: "Update weight" }));
  expect(form.queryByLabelText(/Scale reading/)).toBeNull();
  expect(form.getByLabelText("What is left")).toBeInstanceOf(HTMLInputElement);
  expect((await purchase()).getByLabelText("Empty spool")).toHaveProperty("value", "");
});

test("a refill can be weighed alone and moved onto a reusable spool", async () => {
  const refill = { ...spool, bought_as: "refill", holder: null } satisfies typeof spool;
  const { api } = await detail(refill, {
    "GET /api/filament/reusable-spools": {
      body: { reusable_spools: [{ id: "holder-1", name: "Reusable A", empty_grams: 210 }] },
    },
  });
  expect(await screen.findByLabelText("Scale reading, filament only")).toBeInstanceOf(HTMLInputElement);
  api.route(`PUT ${path}/holder`, ({ body }) => {
    expect(body).toEqual({ reusable_spool_id: "holder-1" });
    const updated = { ...refill, holder: { kind: "reusable", id: "holder-1", name: "Reusable A", empty_grams: 210 } };
    api.route(`GET ${path}`, { body: updated });
    return { body: updated };
  });
  await click("Put on a reusable spool");
  const picker = await dialog(/Put spool .* on a reusable spool/);
  fireEvent.click(await picker.findByRole("radio", { name: /Reusable A/ }));
  await picker.findByRole("heading", { name: "After this" });
  submit("Put on spool", picker);
  await screen.findByLabelText("Scale reading, with the spool");
  expect(remaining()).toBe("640");
});

test("a refill can create a reusable type without leaving the holder picker", async () => {
  const holderPath = "/api/filament/reusable-spools";
  const refill = { ...spool, bought_as: "refill", holder: null } satisfies typeof spool;
  const { api } = await detail(refill, { [`GET ${holderPath}`]: { body: { reusable_spools: [] } } });
  const saved = { id: "replacement-holder", name: "New core", empty_grams: 220 };
  api.route(`POST ${holderPath}`, ({ body }) => {
    expect(body).toEqual({ name: "New core", empty_weight_grams: 220 });
    api.route(`GET ${holderPath}`, { body: { reusable_spools: [saved] } });
    return { status: 201, body: saved };
  });
  await click("Put on a reusable spool");
  const picker = await dialog(/Put spool .* on a reusable spool/);
  submit("Put on spool", picker);
  expect((await picker.findByRole("alert")).getAttribute("data-error")).toBe("no_holder");
  await click("+ Add a reusable spool type", picker);
  await click("Add", picker);
  expect(picker.getByText("Name the reusable spool.").getAttribute("data-error")).toBe("no_name");
  enter("Name", " New core ", picker);
  enter("Empty weight", "unknown", picker);
  await click("Add", picker);
  expect(picker.getByText("Enter its empty weight in grams.").getAttribute("data-error")).toBe("invalid_weight");
  enter("Empty weight", "220", picker);
  await click("Add", picker);
  expect(await picker.findByRole("radio", { name: "New core 220 g empty", checked: true })).toBeInstanceOf(
    HTMLInputElement,
  );
  expect(picker.queryByRole("textbox", { name: "Name" })).toBeNull();
  expect(picker.getByRole("heading", { name: "After this" }).tagName).toBe("H3");
});

test("purchase edits preserve what the spool was bought as", async () => {
  const { api } = await detail();
  const form = await purchase();
  expect(form.queryByRole("combobox", { name: "Purchased as" })).toBeNull();
  enter("Purchased from", "New seller", form);
  enter("Purchase order number", "PO-22", form);
  api.route(`PATCH ${path}`, ({ body }) => {
    expect(body).toEqual({
      starting_weight_grams: 1000,
      empty_spool_weight_grams: 145,
      price: 24.99,
      currency: "USD",
      bought_on: "2026-01-01",
      seller: "New seller",
      order_number: "PO-22",
      lot: "Test lot",
      notes: null,
    });
    const updated = { ...spool, seller: "New seller", order_number: "PO-22" };
    api.route(`GET ${path}`, { body: updated });
    return { body: updated };
  });
  submit("Save", form);
  expect(await screen.findByText("PO-22")).toBeInstanceOf(HTMLElement);
});

test("purchase edits reject a nonnumeric price", async () => {
  await detail();
  const form = await purchase();
  enter("Price", "unclear", form);
  submit("Save", form);
  expect((await form.findByRole("alert")).getAttribute("data-error")).toBe("invalid_price");
});

test("archiving asks why and keeps the remaining amount", async () => {
  const { api } = await detail();
  const editor = await finishing();
  await click("Archive", editor);
  expect((await editor.findByRole("alert")).getAttribute("data-error")).toBe("no_reason");
  await click("Damaged", editor);
  api.route(`POST ${path}/archive`, ({ body }) => {
    expect(body).toEqual({ reason: "damaged" });
    const updated = { ...spool, archived_at: at, archive_reason: "damaged" };
    api.route(`GET ${path}`, { body: updated });
    return { body: updated };
  });
  await click("Archive", editor);
  await screen.findByRole("region", { name: "Used up" });
  expect(remaining()).toBe("640");
});

test("marking a spool used up sets remaining weight to zero and removes stock controls", async () => {
  const { api } = await detail();
  api.route(`POST ${path}/used-up`, () => {
    api.route(`GET ${path}`, { body: archived });
    return { body: archived };
  });
  await click("Mark as used up", await finishing());
  await screen.findByRole("region", { name: "Used up" });
  await waitFor(() => expect(remaining()).toBe("0"));
  expect(screen.queryByRole("button", { name: "Update weight" })).toBeNull();
});

test("Not used up after all takes remaining weight and restores stock", async () => {
  const { api } = await detail(archived);
  api.route(`POST ${path}/restore`, ({ body }) => {
    expect(body).toEqual({ remaining_grams: 120 });
    const updated = { ...spool, remaining_grams: 120 };
    api.route(`GET ${path}`, { body: updated });
    return { body: updated };
  });
  await click("Not used up after all");
  const form = within(await screen.findByRole("form", { name: "Not used up after all" }));
  enter("Or set what is left", "120", form);
  submit("Put back", form);
  await screen.findByRole("button", { name: "Update weight" });
  expect(screen.queryByRole("region", { name: "Used up" })).toBeNull();
});

test("removing a used-up spool can be refused, then restored to Used up", async () => {
  const { api } = await detail(archived, {
    [`POST ${path}/removed`]: { status: 409, body: { error: "Changed elsewhere" } },
  });
  await click("Remove");
  await within(await screen.findByRole("region", { name: "Used up" })).findByRole("alert");
  const removed = { ...archived, removed_at: at };
  api.route(`POST ${path}/removed`, () => {
    api.route(`GET ${path}`, { body: removed });
    return { body: removed };
  });
  await click("Remove");
  const banner = within(await screen.findByRole("region", { name: "Removed" }));
  api.route(`DELETE ${path}/removed`, () => {
    api.route(`GET ${path}`, { body: archived });
    return { body: archived };
  });
  await click("Restore", banner);
  await screen.findByRole("region", { name: "Used up" });
  expect(screen.queryByRole("region", { name: "Removed" })).toBeNull();
});

test("deleting a spool without history asks first and goes to My spools", async () => {
  await detail(spool, {
    [`GET ${path}/deleting`]: { body: { prints: 0, grams: 0, drying_runs: 0, tags: 0 } },
    [`DELETE ${path}`]: { status: 204 },
  });
  await click("Delete…", await finishing());
  const confirm = await dialog(/Delete spool .*\?/);
  submit("Delete spool", confirm);
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools"));
});

test.each([true, false])("deleting a used spool transfers history; take usage: %s", async (take) => {
  await detail(spool, {
    [`GET ${path}/deleting`]: { body: { prints: 2, grams: 140, drying_runs: 1, tags: 1 } },
    [`DELETE ${path}`]: ({ query }) => {
      expect(Object.fromEntries(new URLSearchParams(query))).toEqual({ replacement, take_usage: String(take) });
      return { status: 204 };
    },
  });
  await click("Delete…", await finishing());
  const confirm = await dialog(/Delete spool/);
  const picker = await confirm.findByRole("combobox", { name: "Move them to" });
  fireEvent.change(picker, { target: { value: replacement } });
  const usage = await confirm.findByRole("checkbox", { name: /Take the 140 g off/ });
  if (!take) fireEvent.click(usage);
  submit("Delete and move", confirm);
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools"));
});

test("a refused delete keeps the confirmation open even when history cannot be read", async () => {
  await detail(spool, { [`DELETE ${path}`]: { status: 409, body: { error: "History needs a replacement" } } });
  await click("Delete…", await finishing());
  const confirm = await dialog(/Delete spool .*\?/);
  submit("Delete spool", confirm);
  expect(await confirm.findByRole("alert")).toBeInstanceOf(HTMLElement);
  expect(confirm.getByRole("button", { name: "Cancel" })).toHaveProperty("disabled", false);
});
