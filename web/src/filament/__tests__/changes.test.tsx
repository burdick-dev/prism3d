import { describe, expect, test } from "bun:test";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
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

  test("a reusable spool type added here shows once after the stream reads the list again", async () => {
    const { api, stream } = await open();
    await act(async () => stream.open());
    await go("/filament/places");
    const card = await screen.findByRole("region", { name: "Reusable spools" });
    const added = { id: "sunlu", name: "Sunlu reusable spool", empty_grams: 180 };
    api.route("POST /api/filament/reusable-spools", { status: 201, body: added });
    const user = userEvent.setup();

    await user.click(within(card).getByRole("button", { name: "+ Type" }));
    await user.type(within(card).getByLabelText("Name"), added.name);
    await user.type(within(card).getByLabelText("Empty weight"), "180");
    await user.click(within(card).getByRole("button", { name: "Add" }));
    await within(card).findByText(added.name);
    const READ = "/api/filament/reusable-spools";
    const before = api.sent("GET", READ).length;
    api.route(`GET ${READ}`, { body: { reusable_spools: [added] } });
    await act(async () => stream.send("reusable", {}));

    await waitFor(() => expect(api.sent("GET", READ).length).toBeGreaterThan(before));
    await act(async () => {});
    expect(within(card).getAllByText(added.name)).toHaveLength(1);
  });
});
