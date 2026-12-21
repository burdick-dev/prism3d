import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import { choose, open } from "./invoice-fixtures";
import { routes } from "./on-order-fixtures";
import { CABINET, place, SHELF_A } from "./place-fixtures";
import { spool12 } from "./spool-fixtures";

const storage = {
  "GET /api/filament/places": {
    body: { places: [place(SHELF_A, "Shelf A"), place(CABINET, "Bin", { kind: "cabinet" })], not_placed: [] },
  },
};

test("Move to a plain shelf sends no spot even when its old home was row 1", async () => {
  const path = `/api/filament/spools/${spool12.code}`;
  const home = { code: SHELF_A, path: "Shelf A", column: 1, row: 1 };
  window.history.replaceState(null, "", `/filament/spools/${spool12.code}`);
  const api = fakeApi({
    ...storage,
    [`GET ${path}`]: { body: { ...spool12, home } },
    [`PUT ${path}/place`]: { body: { ...spool12, place: { ...home, name: "Shelf A", kind: "shelf" } } },
  });
  render(<FilamentApp />);
  const user = userEvent.setup();
  const where = await screen.findByRole("region", { name: "Where it is" });
  await user.click(within(where).getByRole("button", { name: "Move" }));
  const dialog = within(screen.getByRole("dialog"));
  await user.click(await dialog.findByRole("radio", { name: /^Shelf A/ }));
  expect(dialog.queryAllByRole("region", { name: /Spot in/ })).toHaveLength(0);
  await user.click(dialog.getByRole("button", { name: "Move" }));
  expect(api.sent("PUT", `${path}/place`)[0]?.body).toEqual({ place: SHELF_A });
});

test("Receive into a plain cabinet never asks for a row", async () => {
  window.history.replaceState(null, "", "/filament/receive?spools=J4DWT");
  const api = fakeApi({
    ...routes,
    ...storage,
    "POST /api/filament/spools/receive": { body: { received: ["J4DWT"] } },
  });
  render(<FilamentApp />);
  const user = userEvent.setup();
  await user.click(await screen.findByRole("radio", { name: /^Bin/ }));
  expect(screen.queryByRole("region", { name: /Spot in/ })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Continue" }));
  expect(screen.getByText("Bin")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Without labels" }));
  expect(api.sent("POST", "/api/filament/spools/receive")[0]?.body).toEqual({
    spools: ["J4DWT"],
    to: { place: CABINET },
  });
});

test("an invoice's arrived rolls go to the shelf by name without choosing a spot", async () => {
  const { user } = await open(storage);
  await choose(user);
  await user.click(await screen.findByRole("button", { name: "Choose arrival" }));
  await user.click(screen.getByRole("button", { name: /^Arrived/ }));
  await user.click(await screen.findByRole("radio", { name: /^Shelf A/ }));
  expect(screen.queryByRole("region", { name: /Spot in/ })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Continue" }));
  await user.click(screen.getByRole("button", { name: "Without labels" }));
  expect(within(screen.getByRole("region", { name: "Arrived" })).getByText("Shelf A")).toBeTruthy();
});
