import { afterEach, expect, test } from "bun:test";
import { fireEvent } from "@testing-library/dom";
import { click, detail, dialog, home, path, screen, spool, storage, submit, waitFor, within } from "./fixture";

afterEach(() => {
  document.body.replaceChildren();
});

async function move() {
  const location = within(await screen.findByRole("region", { name: "Where it is" }));
  await click("Move", location);
  const picker = await dialog(/Move spool/);
  await picker.findByRole("radio", { name: /Cube shelf/ });
  return picker;
}

type Queries = ReturnType<typeof within>;
async function choose(picker: Queries, name: string | RegExp) {
  fireEvent.click(await picker.findByRole("radio", { name }));
}

test("Return puts a spool back at its exact home from the location card", async () => {
  const updated = { ...spool, place: storage };
  const { api } = await detail(spool, {
    [`POST ${path}/return`]: () => {
      api.route(`GET ${path}`, { body: updated });
      return { body: updated };
    },
  });
  const location = within(await screen.findByRole("region", { name: "Where it is" }));
  await click("Return to its home", location);
  expect(await location.findByText(home.path)).toBeInstanceOf(HTMLElement);
  expect(location.queryByRole("button", { name: "Return to its home" })).toBeNull();
});

test("Move starts at the home coordinates when returning toward that shelf", async () => {
  const { api } = await detail();
  const picker = await move();
  await choose(picker, /Cube shelf/);
  const column = within(await picker.findByRole("group", { name: "Column" }));
  const row = within(picker.getByRole("group", { name: "Row" }));
  expect(column.getByRole("button", { name: "3" }).getAttribute("aria-pressed")).toBe("true");
  expect(row.getByRole("button", { name: "1" }).getAttribute("aria-pressed")).toBe("true");
  await click("2", row);
  api.route(`PUT ${path}/place`, ({ body }) => {
    expect(body).toEqual({ place: "SHE", column: 3, row: 2 });
    const updated = { ...spool, place: { ...storage, row: 2, path: "Cube shelf, column 3, row 2" } };
    api.route(`GET ${path}`, { body: updated });
    return { body: updated };
  });
  submit("Move", picker);
  await screen.findByText("Cube shelf, column 3, row 2");
});

test("a shelf choice without a needed row stays open; changing the row clears the refusal", async () => {
  await detail(
    { ...spool, place: storage },
    {
      [`PUT ${path}/place`]: ({ body }) => {
        expect(body).toEqual({ place: "SHE", column: 3 });
        return { status: 422, body: { error: "Choose a row" } };
      },
    },
  );
  const picker = await move();
  const row = within(await picker.findByRole("group", { name: "Row" }));
  await click("1", row);
  submit("Move", picker);
  await picker.findByRole("alert");
  await click("1", row);
  await waitFor(() => expect(picker.queryByRole("alert") === null).toBe(true));
});

test.each([
  { label: /Cabinet/, input: "Row", number: "2", body: { place: "CAB", row: 2 } },
  { label: /Dryer/, input: null, number: null, body: { place: "DRY" } },
  { label: /External/, input: null, number: null, body: { place: "EXT" } },
  { label: /Workshop A/, input: "Position", number: "3", body: { place: "AMS", position: 3 } },
  { label: "Holding", input: null, number: null, body: { place: null } },
])("each destination sends only its own coordinates: $label", async ({ label, input, number, body }) => {
  let recorded: unknown;
  await detail(spool, {
    [`PUT ${path}/place`]: (request) => {
      recorded = request.body;
      return { body: spool };
    },
  });
  const picker = await move();
  expect(picker.queryByRole("radio", { name: /Former holder/ })).toBeNull();
  await choose(picker, label);
  if (input && number) {
    const positions = within(await picker.findByRole("group", { name: input }));
    await click(number, positions);
  }
  expect(picker.queryByRole("group", { name: "Column" })).toBeNull();
  submit("Move", picker);
  await waitFor(() => expect(screen.queryByRole("dialog") === null).toBe(true));
  expect(recorded).toEqual(body);
});

test("a spool in Holding with no home has only Move", async () => {
  await detail({ ...spool, home: null, place: null });
  const location = within(await screen.findByRole("region", { name: "Where it is" }));
  expect(location.getByRole("button", { name: "Move" })).toBeInstanceOf(HTMLButtonElement);
  expect(location.queryByRole("button", { name: "Return to its home" })).toBeNull();
});

test("standalone stock still moves to storage without showing printers or RFID", async () => {
  await detail({ ...spool, place: null }, {}, { standalone: true, attributes: { search: "?from=printers" } });
  expect((await screen.findByRole("link", { name: "← My spools" })).getAttribute("href")).toBe("/filament/spools");
  const tags = within(await screen.findByRole("region", { name: "Tags" }));
  expect(tags.queryByRole("button", { name: "Link from slot…" })).toBeNull();
  const picker = await move();
  expect(picker.queryByRole("radio", { name: /Workshop A|External/ })).toBeNull();
  expect(picker.getByRole("radio", { name: /Cube shelf/ })).toBeInstanceOf(HTMLInputElement);
});

test("a home without coordinates is still a Return destination", async () => {
  await detail({ ...spool, place: null, home: { ...home, column: null, row: null, path: "Cube shelf" } });
  const picker = await move();
  await choose(picker, /Cube shelf/);
  const row = within(await picker.findByRole("group", { name: "Row" }));
  expect(row.getAllByRole("button", { pressed: false })).toHaveLength(2);
  expect(picker.getByRole("button", { name: "Return to its home" })).toBeInstanceOf(HTMLButtonElement);
});

test("Return in the Move dialog uses the stored home even when display names match", async () => {
  const butNotHome = { ...spool, place: { ...storage, code: "OTHER", path: "Cube shelf", column: null, row: null } };
  const { api } = await detail(butNotHome, {
    [`POST ${path}/return`]: () => {
      const updated = { ...spool, place: storage };
      api.route(`GET ${path}`, { body: updated });
      return { body: updated };
    },
  });
  await click("Return to its home", await move());
  await screen.findByText(home.path);
});
