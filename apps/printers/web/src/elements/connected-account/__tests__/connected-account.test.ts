import { expect, spyOn, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { settle, status } from "../../../settings/__tests__/fixture";
import { accounts, click, connection, discovery, mount, path, printer, returned, saved, target } from "./fixture";

test("a captured return waits for visible General, verifies the account and checks for printers once", async () => {
  const view = mount(
    {
      [`GET ${path}`]: saved,
      [`POST ${path}/printers`]: () => discovery([]),
    },
    {
      visible: false,
      returnUrl: returned(connection.id),
    },
  );
  await view.element.updateComplete;
  expect(view.calls).toEqual([]);
  view.element.settings = { ...view.settings, visible: true };
  await view.screen.findByText("No printers found");
  expect(view.sent(`POST ${path}/printers`)).toEqual([target]);
  await waitFor(() => expect(view.document.activeElement?.textContent).toBe(connection.name));
  fireEvent.click(view.screen.getByRole("button", { name: "Not now" }));
  await waitFor(() => expect(view.screen.queryByRole("dialog") === null).toBe(true));
  view.element.settings = view.settings;
  await view.element.updateComplete;
  view.element.settings = { ...view.settings, visible: true };
  await view.element.updateComplete;
  expect(view.sent(`POST ${path}/printers`)).toEqual([target]);
});

test("a captured return can survive initial read failure, but not replay after its verified discovery", async () => {
  const other = { ...connection, id: connection.revision, name: "Other Prusa" };
  const view = mount(
    {
      [`GET ${path}`]: () => status(503),
      [`POST ${path}/printers`]: () => discovery([printer]),
      [`POST ${path}/test`]: () => status(204),
    },
    { returnUrl: returned(connection.id) },
  );
  await view.screen.findByRole("button", { name: "Retry" });
  expect(view.sent(`POST ${path}/printers`)).toEqual([]);
  view.route(`GET ${path}`, () => accounts([other, connection]));
  await click(view, "Retry");
  await view.screen.findByRole("button", { name: "Review printers" });
  expect(view.sent(`POST ${path}/printers`)).toEqual([target]);
  view.route(`GET ${path}`, () => status(503));
  await click(view, "Test connection");
  await view.screen.findByRole("button", { name: "Retry" });
  view.route(`GET ${path}`, saved);
  await click(view, "Retry");
  await view.screen.findByRole("group", { name: connection.name });
  expect(view.screen.queryByRole("dialog")).toBeNull();
  expect(view.sent(`POST ${path}/printers`)).toEqual([target]);
});

test("manual discovery recovers from a throttle and an empty result without auto-checking", async () => {
  const view = mount({ [`GET ${path}`]: saved, [`POST ${path}/printers`]: () => status(429) });
  await click(view, "Manage");
  expect(view.sent(`POST ${path}/printers`)).toEqual([]);
  await click(view, "Check for new printers");
  expect((await view.screen.findByRole("alert")).dataset["error"]).toBe("limited");
  view.route(`POST ${path}/printers`, () => discovery([]));
  await click(view, "Retry printer check");
  await view.screen.findByRole("button", { name: "Not now" });
  expect(view.screen.queryByRole("button", { name: "Review printers" })).toBeNull();
  view.route(`POST ${path}/printers`, () => discovery([printer]));
  await click(view, "Retry printer check");
  await view.screen.findByRole("button", { name: "Review printers" });
  expect(view.screen.queryByRole("alert")).toBeNull();
  expect(view.sent(`POST ${path}/printers`).at(-1)).toEqual(target);
});

test("an unauthorized connection test drops earlier private discovery and saved accounts", async () => {
  const view = mount(
    {
      [`GET ${path}`]: saved,
      [`POST ${path}/printers`]: () => discovery([printer]),
      [`POST ${path}/test`]: () => status(401),
    },
    { returnUrl: returned(connection.id) },
  );
  await view.screen.findByRole("button", { name: "Review printers" });
  await click(view, "Test connection");
  await view.screen.findByRole("button", { name: "Sign in to Prism3D" });
  expect(view.screen.queryByRole("group", { name: connection.name })).toBeNull();
  expect(view.screen.queryByRole("dialog")).toBeNull();
});

test("discovery tests selected printers and sends only passing proofs after explicit enrollment confirmation", async () => {
  const local = "858b063a-bfc4-468e-9848-8337269b6ffa";
  const first = { id: "one", organization_id: null, name: "XL", model: "XL", online: true, state: "Idle" };
  const second = { ...first, id: "two", organization_id: "team", name: "Mini", online: false };
  const view = mount({
    [`GET ${path}`]: saved,
    [`POST ${path}/printers`]: () => discovery([first, second]),
    [`POST ${path}/test-printers`]: () =>
      Response.json({
        results: [
          {
            id: "one",
            organization_id: null,
            status: "passed",
            proof: "fixture-proof",
            local_id: local,
            local_name: "Bench XL",
          },
          { id: "two", organization_id: "team", status: "offline" },
        ],
      }),
    [`POST ${path}/enroll`]: () => status(204),
  });
  fireEvent.click(await view.screen.findByRole("button", { name: "Manage" }));
  fireEvent.click(await view.screen.findByRole("button", { name: "Check for new printers" }));
  fireEvent.click(await view.screen.findByRole("button", { name: "Review printers" }));
  fireEvent.click(await view.screen.findByRole("button", { name: "Select all available" }));
  const testSelected = view.screen.getByRole<HTMLButtonElement>("button", { name: "Test selected" });
  await waitFor(() => expect(testSelected.disabled).toBe(false));
  fireEvent.click(testSelected);
  fireEvent.click(await view.screen.findByRole("button", { name: "Continue with 1 printer" }));
  const location = await view.screen.findByRole("textbox", { name: "Location (optional)" });
  expect(view.document.activeElement?.textContent).toBe("Choose private names and locations for 1 printer.");
  fireEvent.input(location, { target: { value: " Loft " } });
  await view.element.updateComplete;
  const form = view.screen.getByRole("button", { name: "Review" }).closest("form");
  if (!form) throw new Error("Review should be the enrollment form's submit action");
  fireEvent.submit(form);
  const confirm = await view.screen.findByRole("button", { name: "Link to Bench XL" });
  expect(view.sent(`POST ${path}/enroll`)).toEqual([]);
  expect(view.sent(`POST ${path}/test-printers`)).toEqual([
    {
      ...target,
      printers: [
        { id: "one", organization_id: null },
        { id: "two", organization_id: "team" },
      ],
    },
  ]);
  fireEvent.click(confirm);
  expect((await view.screen.findByRole("link", { name: "Done" })).getAttribute("href")).toBe("/");
  expect(view.sent(`POST ${path}/enroll`)).toEqual([
    {
      ...target,
      printers: [
        { id: "one", organization_id: null, name: "XL", proof: "fixture-proof", location: "Loft", local_id: local },
      ],
    },
  ]);
});

test("does not admit discovery against a replaced connection revision", async () => {
  const view = mount({
    [`GET ${path}`]: saved,
    [`POST ${path}/printers`]: () => discovery([]),
  });
  fireEvent.click(await view.screen.findByRole("button", { name: "Manage" }));
  view.route(`GET ${path}`, () =>
    Response.json({ enabled: true, connections: [{ ...connection, revision: connection.id, name: "New connection" }] }),
  );
  fireEvent.click(await view.screen.findByRole("button", { name: "Check for new printers" }));
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect(view.screen.queryByRole("dialog")).toBeNull();
  expect(view.screen.getByRole("group", { name: "New connection" })).toBeTruthy();
});

test("after the accounts visit is removed, a pending authorization handoff cannot navigate", async () => {
  const pending = Promise.withResolvers<Response>();
  const view = mount({ [`GET ${path}`]: saved, [`POST ${path}/connect`]: () => pending.promise });
  fireEvent.click(await view.screen.findByRole("button", { name: "Manage" }));
  fireEvent.click(await view.screen.findByRole("button", { name: "Use a different account" }));
  const dialog = within(await view.screen.findByRole("dialog", { name: "Prusa account" }));
  fireEvent.click(dialog.getByRole("button", { name: "Connect on Prusa’s site" }));
  await dialog.findByRole("button", { name: "Opening Prusa…" });
  const location = view.document.defaultView?.location;
  if (!location) throw new Error("Fixture has no navigation target");
  using assign = spyOn(location, "assign").mockImplementation(() => {});
  view.element.remove();
  pending.resolve(Response.json({ authorization_url: "https://mcp.prusa3d.com/authorize?fixture=1" }));
  await settle();
  expect(assign).not.toHaveBeenCalled();
});
