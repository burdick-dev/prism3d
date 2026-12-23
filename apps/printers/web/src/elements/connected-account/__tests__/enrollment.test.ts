import { expect, test } from "bun:test";
import { fireEvent } from "@testing-library/dom";
import { status } from "../../../settings/__tests__/fixture";
import {
  accounts,
  click,
  connection,
  discovery,
  mount,
  path,
  printer,
  reviewPrinters,
  saved,
  submit,
  target,
} from "./fixture";

const key = { id: printer.id, organization_id: printer.organization_id };
const passed = { ...key, status: "passed", proof: "fixture-proof" };
const results = (...items: unknown[]) => Response.json({ results: items });

test("a malformed discovery result cannot open review and can be retried", async () => {
  const view = mount({
    [`GET ${path}`]: saved,
    [`POST ${path}/printers`]: () => discovery([printer, printer]),
  });
  await click(view, "Manage");
  await click(view, "Check for new printers");
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("unreachable");
  expect(view.screen.queryByRole("button", { name: "Review printers" })).toBeNull();
  view.route(`POST ${path}/printers`, () => discovery([printer]));
  await click(view, "Retry printer check");
  expect(await view.screen.findByRole("button", { name: "Review printers" })).toBeTruthy();
});

test.each([
  { error: "missing proof", result: { ...key, status: "passed" } },
  { error: "wrong printer", result: { ...passed, id: "two" } },
  { error: "incomplete link", result: { ...passed, local_id: connection.id } },
])("a check with $error is not admitted to enrollment", async ({ result }) => {
  const view = mount({
    [`GET ${path}`]: saved,
    [`POST ${path}/printers`]: () => discovery([printer]),
    [`POST ${path}/test-printers`]: () => results(result),
  });
  await reviewPrinters(view);
  await click(view, "Select all available");
  await click(view, "Test selected");
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("unreachable");
  expect(view.screen.queryByRole("button", { name: "Continue with 1 printer" })).toBeNull();
});

test("test-printers 422 preserves the selection for correction and a subsequent retry", async () => {
  const view = mount({
    [`GET ${path}`]: saved,
    [`POST ${path}/printers`]: () => discovery([printer]),
    [`POST ${path}/test-printers`]: () => status(422),
  });
  await reviewPrinters(view);
  await click(view, "Select all available");
  await click(view, "Test selected");
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("selection");
  expect(view.screen.getByRole<HTMLInputElement>("checkbox", { name: /XL/ }).checked).toBe(true);
  view.route(`POST ${path}/test-printers`, () => results(passed));
  await click(view, "Test selected");
  expect(await view.screen.findByRole("button", { name: "Continue with 1 printer" })).toBeTruthy();
  expect(view.screen.queryByRole("alert")).toBeNull();
});

test("enroll 422 keeps the edited draft available for review and another confirmation", async () => {
  const view = mount({
    [`GET ${path}`]: saved,
    [`POST ${path}/printers`]: () => discovery([printer], true),
    [`POST ${path}/test-printers`]: () => results(passed),
    [`POST ${path}/enroll`]: () => status(422),
  });
  await reviewPrinters(view);
  await click(view, "Select all available");
  await click(view, "Test selected");
  await click(view, "Continue with 1 printer");
  const name = view.screen.getByRole<HTMLInputElement>("textbox", { name: "Printer name" });
  fireEvent.input(name, { target: { value: "   " } });
  await view.element.updateComplete;
  expect(view.screen.getByRole<HTMLButtonElement>("button", { name: "Review" }).disabled).toBe(true);
  fireEvent.input(name, { target: { value: " Upstairs XL " } });
  await view.element.updateComplete;
  await submit(view, "Review");
  await click(view, "Add 1 printer");
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("selection");
  expect(view.screen.queryByRole("link", { name: "Done" })).toBeNull();
  await click(view, "Back");
  expect((await view.screen.findByRole<HTMLInputElement>("textbox", { name: "Printer name" })).value).toBe(
    " Upstairs XL ",
  );
  view.route(`POST ${path}/enroll`, () => status(204));
  await submit(view, "Review");
  await click(view, "Add 1 printer");
  expect(await view.screen.findByRole("link", { name: "Done" })).toBeTruthy();
});

test("an enrollment conflict drops the draft and requires rediscovery", async () => {
  const view = mount({
    [`GET ${path}`]: saved,
    [`POST ${path}/printers`]: () => discovery([printer]),
    [`POST ${path}/test-printers`]: () => results(passed),
    [`POST ${path}/enroll`]: () => status(409),
  });
  await reviewPrinters(view);
  await click(view, "Select all available");
  await click(view, "Test selected");
  await click(view, "Continue with 1 printer");
  await submit(view, "Review");
  await click(view, "Add 1 printer");
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("printers_changed");
  expect(view.screen.queryByRole("button", { name: "Add 1 printer" })).toBeNull();
  expect(view.screen.queryByRole("button", { name: "Review printers" })).toBeNull();
  await click(view, "Retry printer check");
  await click(view, "Review printers");
  expect(view.screen.getByRole<HTMLInputElement>("checkbox", { name: /XL/ }).checked).toBe(false);
});

test("a printer check conflict against a replaced connection cannot be retried in the old dialog", async () => {
  const view = mount({
    [`GET ${path}`]: saved,
    [`POST ${path}/printers`]: () => discovery([printer]),
    [`POST ${path}/test-printers`]: () => status(409),
  });
  await reviewPrinters(view);
  await click(view, "Select all available");
  view.route(`GET ${path}`, () => accounts([{ ...connection, revision: connection.id }]));
  await click(view, "Test selected");
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect(view.screen.queryByRole("dialog")).toBeNull();
});

test("retrying failed checks retains prior passes and excludes a printer that was added elsewhere", async () => {
  const other = { ...printer, id: "two", name: "Mini", online: false };
  const added = { ...printer, id: "three", name: "Core", model: null, online: null, state: null };
  const view = mount({
    [`GET ${path}`]: saved,
    [`POST ${path}/printers`]: () => discovery([printer, other, added]),
    [`POST ${path}/test-printers`]: () =>
      results(
        passed,
        { ...key, id: other.id, status: "unavailable" },
        { ...key, id: added.id, status: "already_added" },
      ),
  });
  await reviewPrinters(view);
  const checkbox = view.screen.getByRole<HTMLInputElement>("checkbox", { name: /Mini/ });
  fireEvent.click(checkbox);
  await view.element.updateComplete;
  expect(checkbox.checked).toBe(true);
  fireEvent.click(checkbox);
  await view.element.updateComplete;
  expect(view.screen.getByRole<HTMLButtonElement>("button", { name: "Test selected" }).disabled).toBe(true);
  await click(view, "Select all available");
  await click(view, "Test selected");
  view.route(`POST ${path}/test-printers`, () => status(429));
  await click(view, "Retry failed check");
  expect((await view.screen.findByRole("alert")).dataset["error"]).toBe("limited");
  view.route(`POST ${path}/test-printers`, () => results({ ...passed, id: other.id }));
  await click(view, "Retry failed check");
  await click(view, "Continue with 2 printers");
  expect(view.sent(`POST ${path}/test-printers`).at(-1)).toEqual({
    ...target,
    printers: [{ ...key, id: other.id }],
  });
  expect(view.screen.getAllByRole("textbox", { name: "Printer name" })).toHaveLength(2);
  await click(view, "Back");
  await click(view, "Back");
  expect(view.screen.queryByRole("checkbox", { name: /Core/ })).toBeNull();
  expect(view.screen.getAllByRole("checkbox")).toHaveLength(2);
});

test("two printers matching the same shared target cannot continue as a pair", async () => {
  const another = { ...printer, id: "two", name: "Mini" };
  const link = { local_id: connection.id, local_name: "Shared printer" };
  const view = mount({
    [`GET ${path}`]: saved,
    [`POST ${path}/printers`]: () => discovery([printer, another]),
    [`POST ${path}/test-printers`]: () => results({ ...passed, ...link }, { ...passed, id: another.id, ...link }),
  });
  await reviewPrinters(view);
  await click(view, "Select all available");
  await click(view, "Test selected");
  expect(await view.screen.findByRole("button", { name: "Back" })).toBeTruthy();
  expect(view.screen.queryByRole("button", { name: "Continue with 2 printers" })).toBeNull();
  await click(view, "Back");
  expect(view.screen.getAllByRole("checkbox")).toHaveLength(2);
});

test.each([
  { title: "add and link", secondLink: {}, confirm: "Add 1 printer and link 1 printer" },
  {
    title: "link only",
    secondLink: { local_id: connection.revision, local_name: "Shared Mini" },
    confirm: "Link 2 printers",
  },
])("confirmation distinguishes $title for a batch", async ({ secondLink, confirm }) => {
  const another = { ...printer, organization_id: "studio", name: "Mini" };
  const response = Promise.withResolvers<Response>();
  const view = mount({
    [`GET ${path}`]: saved,
    [`POST ${path}/printers`]: () => discovery([printer, another]),
    [`POST ${path}/test-printers`]: () =>
      results(
        { ...passed, local_id: connection.id, local_name: "Shared XL" },
        { ...passed, organization_id: another.organization_id, ...secondLink },
      ),
    [`POST ${path}/enroll`]: () => response.promise,
  });
  await reviewPrinters(view);
  await click(view, "Select all available");
  await click(view, "Test selected");
  await click(view, "Continue with 2 printers");
  await submit(view, "Review");
  expect(view.sent(`POST ${path}/enroll`)).toEqual([]);
  await click(view, confirm);
  expect((await view.screen.findByRole<HTMLButtonElement>("button", { name: "Linking…" })).disabled).toBe(true);
  expect(view.screen.queryByRole("link", { name: "Done" })).toBeNull();
  response.resolve(status(204));
  await view.screen.findByRole("link", { name: "Done" });
  expect(view.sent(`POST ${path}/enroll`)).toEqual([
    {
      ...target,
      printers: [
        { ...key, name: "XL", location: null, proof: "fixture-proof", local_id: connection.id },
        {
          ...key,
          organization_id: "studio",
          name: "Mini",
          location: null,
          proof: "fixture-proof",
          ...(secondLink.local_id ? { local_id: secondLink.local_id } : {}),
        },
      ],
    },
  ]);
});
