import { describe, expect, test } from "bun:test";
import { act, render, screen } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import { STREAM } from "../data/changes";
import { navigate } from "../data/location";
import type { Shelf } from "../data/spools";
import { places } from "./place-fixtures";
import { shelf } from "./spool-fixtures";

const SHELF = "GET /api/filament/spools";

const counted = (spools: number): Shelf => ({ ...shelf, counts: { ...shelf.counts, spools } });
const tile = (spools: number) => screen.findByRole("button", { name: `Spools ${spools}` });
const go = (address: string) => act(async () => navigate(address));

/** My spools open, with the change stream given to it but not open yet. */
async function open() {
  window.history.replaceState(null, "", "/filament/spools");
  const api = fakeApi({
    [SHELF]: { body: counted(3) },
    "GET /api/filament/spools/used-up": { body: { spools: [] } },
    "GET /api/filament/places": { body: places },
    "GET /api/filament/reusable-spools": { body: { reusable_spools: [] } },
  });
  const stream = api.stream(STREAM);
  render(<FilamentApp />);
  await tile(3);
  expect(stream.opened()).toBe(1);
  const reads = () => api.sent("GET", "/api/filament/spools").length;
  return { api, stream, reads };
}

describe("the change stream", () => {
  test("a spool changed elsewhere shows on the page without a reload", async () => {
    const { api, stream } = await open();
    await act(async () => stream.open());

    api.route(SHELF, { body: counted(4) });
    await act(async () => stream.send("spools", { ids: ["K7Q2M"] }));

    expect(await tile(4)).toBeTruthy();
  });

  test("while it is open, coming back to a page reads nothing again", async () => {
    const { api, stream, reads } = await open();
    await act(async () => stream.open());
    await tile(3);
    const before = reads();

    // A change the stream did not announce would show if the page read again.
    api.route(SHELF, { body: counted(9) });
    await go("/filament/places");
    await screen.findByRole("region", { name: "Shelf A" });
    await go("/filament/spools");

    expect(await tile(3)).toBeTruthy();
    // Reading nothing is the point: the shelf was not asked for again.
    expect(reads()).toBe(before);
  });

  test("while it is down, every visit reads again", async () => {
    const { api, stream } = await open();
    await act(async () => stream.open());
    await act(async () => stream.drop());

    api.route(SHELF, { body: counted(5) });
    await go("/filament/places");
    await screen.findByRole("region", { name: "Shelf A" });
    await go("/filament/spools");

    expect(await tile(5)).toBeTruthy();
  });

  test("when it opens again, the page reads again: a change may have been missed meanwhile", async () => {
    const { api, stream } = await open();
    await act(async () => stream.open());
    await act(async () => stream.drop());

    api.route(SHELF, { body: counted(6) });
    await act(async () => stream.open());

    expect(await tile(6)).toBeTruthy();
  });

  test("a reset reads the page again: the service missed what changed", async () => {
    const { api, stream } = await open();
    await act(async () => stream.open());

    api.route(SHELF, { body: counted(7) });
    await act(async () => stream.send("reset", {}));

    expect(await tile(7)).toBeTruthy();
  });
});
