import { expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import { spool12 } from "./spool-fixtures";

test("a guest can read weight and location but not change stock", async () => {
  window.history.replaceState(null, "", "/filament/spools/K7Q2M");
  fakeApi({ "GET /api/filament/spools/K7Q2M": { body: spool12 } });
  render(<FilamentApp />);
  await screen.findByText("640 g");
  expect(screen.getByText("H2D Workshop A, position 2")).toBeTruthy();
  expect(screen.queryByText("Purchase details")).toBeNull();
  expect(screen.queryByText("112-4471")).toBeNull();
  expect(screen.queryByRole("button", { name: /Move|Return|Edit|Dry|Delete|Weigh|Update|Archive/i })).toBeNull();
});

test("a guest following an add link gets sign-in rather than an editor", () => {
  window.history.replaceState(null, "", "/filament/spools/new");
  fakeApi();
  render(<FilamentApp />);
  expect(screen.getByText(/to change filament inventory/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Save/ })).toBeNull();
});
