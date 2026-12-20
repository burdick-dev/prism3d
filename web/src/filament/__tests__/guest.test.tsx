import { expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import { run } from "./drying-fixtures";
import { routes } from "./on-order-fixtures";
import { chip, DRYER, places } from "./place-fixtures";
import { shelf, spool12 } from "./spool-fixtures";

test("a guest can read weight and location but not change stock", async () => {
  window.history.replaceState(null, "", "/filament/spools/K7Q2M");
  fakeApi({ "GET /api/filament/spools/K7Q2M": { body: { ...spool12, drying: [run("sunlu")] } } });
  render(<FilamentApp />);
  await screen.findByText("640 g");
  expect(screen.getByText("H2D Workshop A, position 2")).toBeTruthy();
  const drying = within(screen.getByRole("region", { name: "Drying" }));
  expect(drying.getByText("55 °C · 6 h")).toBeTruthy();
  expect(drying.queryByRole("button", { name: /Record|Edit drying/ })).toBeNull();
  expect(screen.queryByText("Purchase details")).toBeNull();
  expect(screen.queryByText("112-4471")).toBeNull();
  expect(screen.queryByRole("button", { name: /Move|Return|Edit|Dry|Delete|Weigh|Update|Archive/i })).toBeNull();
});

test("Guests browse storage and printer slots without editing, reordering or returning spools", async () => {
  window.history.replaceState(null, "", "/filament/places");
  const loose = chip("K2BWN", "Charcoal", { home: "Shelf A" });
  fakeApi({ "GET /api/filament/places": { body: { ...places, not_placed: [loose] } } });
  render(<FilamentApp />);
  const rack = await screen.findByRole("region", { name: "Shelf A" });
  expect(within(rack).getByRole("link", { name: /Black · D4GKR/ })).toBeTruthy();
  expect(screen.getByText("Its home is Shelf A.")).toBeTruthy();
  expect(screen.getByText("H2D Workshop B")).toBeTruthy();
  expect(
    screen.queryByRole("button", {
      name: /Add a place|Add a spool|Assign a spool|Edit|Record drying|Rename|Return spool/i,
    }),
  ).toBeNull();
});

test("Guests can open a dryer and see its place code without editing it or recording a run", async () => {
  window.history.replaceState(null, "", `/filament/places/${DRYER}`);
  const place = { ...places.places.find(({ code }) => code === DRYER), path: "Sunlu dryer" };
  fakeApi({ [`GET /api/filament/places/${DRYER}`]: { body: { place, shelf } } });
  render(<FilamentApp />);
  await screen.findByRole("heading", { name: "Sunlu dryer" });
  expect(screen.getByRole("button", { name: "Place code" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Edit|Rename|Record drying/ })).toBeNull();
});

test("Guests can open on-order spools but cannot receive one or select several", async () => {
  window.history.replaceState(null, "", "/filament/spools?ordered=true");
  fakeApi(routes);
  render(<FilamentApp />);
  const orders = within(await screen.findByRole("region", { name: "On order" }));
  await orders.findByRole("link", { name: "Ocean Blue" });
  expect(orders.getAllByRole("listitem")).toHaveLength(3);
  expect(orders.queryByRole("link", { name: /Receive/i })).toBeNull();
  expect(orders.queryByRole("button", { name: /receive/i })).toBeNull();
});

test("a guest following an add link gets sign-in rather than an editor", () => {
  window.history.replaceState(null, "", "/filament/spools/new");
  fakeApi();
  render(<FilamentApp />);
  expect(screen.getByText(/to change filament inventory/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Save/ })).toBeNull();
});
