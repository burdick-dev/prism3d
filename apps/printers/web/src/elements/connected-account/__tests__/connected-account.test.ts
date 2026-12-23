import { expect, spyOn, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { fixture, settle, status } from "../../../settings/__tests__/fixture";
import { element } from "../connected-account";

const path = "/api/connected-accounts/prusa";
const connection = {
  id: "67156da3-620e-499c-889b-8359d95ddd16",
  revision: "1896056c-abd2-4660-9835-8a297c78f4b4",
  name: "Home Prusa",
  status: "connected",
  checked_at: "2025-01-01T12:00:00Z",
  prusa_connect_verified: true,
  printables_verified: false,
};
const target = { id: connection.id, revision: connection.revision };
const saved = () => Response.json({ enabled: true, connections: [connection] });
const discovery = (printers: unknown[]) => Response.json({ printers, truncated: false });
const mount = (routes: Parameters<typeof fixture>[2], input?: Parameters<typeof fixture>[3]) =>
  fixture("printers-connected-account", element, routes, input);

test("a captured return waits for visible General, verifies the account and checks for printers once", async () => {
  const view = mount(
    {
      [`GET ${path}`]: saved,
      [`POST ${path}/printers`]: () => discovery([]),
    },
    {
      visible: false,
      returnUrl: new URL(
        `https://fixture.invalid/settings?category=general&prusa=connected&prusa_id=${connection.id}#connected-accounts`,
      ),
    },
  );
  await view.element.updateComplete;
  expect(view.calls).toEqual([]);
  view.element.settings = { ...view.settings, visible: true };
  await view.screen.findByText("No printers found");
  expect(view.sent(`POST ${path}/printers`)).toEqual([target]);
  await waitFor(() => expect(view.document.activeElement?.textContent).toBe(connection.name));
  fireEvent.click(view.screen.getByRole("button", { name: "Not now" }));
  await waitFor(() => expect(view.screen.queryByRole("dialog")).toBeNull());
  view.element.settings = view.settings;
  await view.element.updateComplete;
  view.element.settings = { ...view.settings, visible: true };
  await view.element.updateComplete;
  expect(view.sent(`POST ${path}/printers`)).toEqual([target]);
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
