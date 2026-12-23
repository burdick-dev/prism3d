import { expect, test } from "bun:test";
import { screen, within } from "@testing-library/dom";
import { getOnOrder } from "../../../data/on-order";
import type { PlaceCard, Places } from "../../../data/places";
import { keys, resource } from "../../../data/query";
import { review } from "../../../invoice/__tests__/samples";
import { button, IMPORT, type Options, openReview, PLACES, pageTitle, panel, type Routes } from "./fixture";

const codes = ["A1AAA", "B2BBB", "C3CCC", "D4DDD", "E5EEE"];
const imported = { status: 201, body: { spools: codes.map((code) => ({ id: code.toLowerCase(), code })) } };
const shelf: PlaceCard = {
  code: "SH2",
  name: "Shelf A",
  kind: "shelf",
  columns: 3,
  rows: 2,
  dehumidifier: false,
  position: 0,
  printer: null,
  label: null,
  unit_model: null,
  positions: null,
  attached: false,
  last_dried: null,
  reported: [],
  notes: [],
  spools: [],
};
const places: Places = { places: [shelf], not_placed: [] };
const jade = {
  name: "PLA Basic · Jade White",
  total: 72,
  gift: false,
  bought_as: "refill",
  net_grams: 1000,
  spools: Array.from({ length: 4 }, () => ({ color_id: "bambu-jade" })),
};
const ocean = { ...jade, name: "PLA Matte · Ocean Blue", total: 24, spools: [{ candidates: ["bambu-ocean"] }] };

async function arrival(routes: Routes = {}, options?: Options) {
  const opened = await openReview({ [IMPORT]: imported, [PLACES]: { body: places }, ...routes }, options);
  await opened.user.click(button("Choose arrival"));
  await pageTitle("Have the spools arrived?");
  return opened;
}

type User = Awaited<ReturnType<typeof arrival>>["user"];

async function chooseShelf(user: User) {
  await user.click(button(/^Arrived/));
  await pageTitle("Where will these go?");
  await user.click(await screen.findByRole("radio", { name: /^Shelf A/ }));
  const spot = within(screen.getByRole("region", { name: "Spot in Shelf A" }));
  await user.click(within(spot.getByRole("group", { name: "Column" })).getByRole("button", { name: "2" }));
  expect(button("Continue").disabled).toBe(true);
  await user.click(within(spot.getByRole("group", { name: "Row" })).getByRole("button", { name: "1" }));
  await user.click(button("Continue"));
  await pageTitle("Print labels?");
}

test("arrived rolls are stored together at the confirmed spot and the labels link to the returned codes", async () => {
  const { user, api } = await arrival();
  await chooseShelf(user);
  await user.click(button("With labels"));
  await pageTitle("Check and import");
  expect(
    within(panel("Arrived"))
      .getAllByRole("listitem")
      .map((row) => row.textContent),
  ).toEqual(["4 × PLA Basic · Jade White", "1 × To be chosen"]);
  expect(api.sent("POST", "/api/filament/invoices/import")).toEqual([]);
  await user.click(button("Import spools"));
  await pageTitle("Spools imported");
  expect(api.sent("POST", "/api/filament/invoices/import")[0]?.body).toEqual({
    order: review.order,
    lines: [jade, ocean],
    to: { place: "SH2", column: 2, row: 1 },
  });
  const done = within(panel("Added to My spools"));
  const labelPaths = done
    .getAllByRole<HTMLAnchorElement>("link", { name: /^Label for/ })
    .map((link) => new URL(link.href).pathname);
  expect(labelPaths).toEqual(codes.map((code) => `/api/filament/labels/spools/${code}.png`));
  expect(done.getByRole("link", { name: "Choose filament" }).getAttribute("href")).toBe(
    "/filament/spools/E5EEE?choose",
  );
});

test("choosing Holding instead of a shelf does not carry over the old coordinates", async () => {
  const { user, api } = await arrival();
  await chooseShelf(user);
  await user.click(button("Change place"));
  await user.click(screen.getByRole("radio", { name: "Holding" }));
  await user.click(button("Continue"));
  await user.click(button("Without labels"));
  await user.click(button("Import spools"));
  await pageTitle("Spools imported");
  expect(api.sent("POST", "/api/filament/invoices/import")[0]?.body).toEqual({
    order: review.order,
    lines: [jade, ocean],
    to: { place: null },
  });
  expect(within(panel("Added to My spools")).queryByRole("link", { name: /^Label for/ })).toBeNull();
});

test("an order not yet arrived is stored with no place, enters On order, and offers no labels", async () => {
  const { user, api } = await arrival();
  await user.click(button(/^On order/));
  await pageTitle("Check and import");
  expect(screen.queryByRole("button", { name: "With labels" })).toBeNull();
  await user.click(button("Back"));
  await pageTitle("Have the spools arrived?");
  await user.click(button(/^On order/));
  await user.click(button("Import on order"));
  await pageTitle("Added on order");
  expect(api.sent("POST", "/api/filament/invoices/import")[0]?.body).toEqual({
    order: review.order,
    lines: [jade, ocean],
    on_order: true,
  });
  expect(within(panel("Waiting for delivery")).getByRole("link", { name: "View on order" }).getAttribute("href")).toBe(
    "/filament/spools?ordered=true",
  );
});

test("an explicit refusal returns to the same edited review", async () => {
  const { user } = await openReview({ [IMPORT]: { status: 422, body: { error: "invented refusal" } } });
  await user.click(
    within(screen.getByRole("article", { name: "Line 01" })).getByRole("button", { name: "Edit count" }),
  );
  await user.click(button("Increase Quantity"));
  await user.click(button("Done"));
  await user.click(button("Choose arrival"));
  await user.click(button(/^On order/));
  await user.click(button("Import on order"));
  await pageTitle("Import was not saved");
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("import_refused");
  await user.click(button("Review again"));
  await pageTitle("Review purchase");
  expect(within(panel("Import summary")).getAllByRole("definition")[0]?.textContent).toBe("7 spools");
});

test("a refusal without details still returns to review without opening labels", async () => {
  const { user } = await arrival({ [IMPORT]: { status: 409 } });
  await user.click(button(/^On order/));
  await user.click(button("Import on order"));
  await pageTitle("Import was not saved");
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("import_refused");
  expect(screen.queryByRole("link", { name: /^Label for/ })).toBeNull();
  await user.click(button("Review again"));
  await pageTitle("Review purchase");
});

test("a connection failure during import offers safe lists instead of retrying an unknown outcome", async () => {
  const { user } = await arrival({
    [IMPORT]: () => {
      throw new TypeError("Disconnected during import");
    },
  });
  await user.click(button(/^On order/));
  await user.click(button("Import on order"));
  await pageTitle("Import not confirmed");
  expect(screen.queryByRole("button", { name: /retry|import on order/i })).toBeNull();
  expect(screen.getByRole("link", { name: "View on order" }).getAttribute("href")).toBe(
    "/filament/spools?ordered=true",
  );
});

test.each([{ status: 502 }, { status: 201, body: { spools: [] } }])(
  "an unconfirmed save offers lists to check, not a potentially duplicate retry",
  async (reply) => {
    const { user } = await arrival({ [IMPORT]: reply });
    await user.click(button(/^On order/));
    await user.click(button("Import on order"));
    await pageTitle("Import not confirmed");
    expect(screen.queryByRole("button", { name: "Review again" })).toBeNull();
    expect(screen.getByRole("link", { name: "View My spools" }).getAttribute("href")).toBe("/filament/spools");
    expect(screen.getByRole("link", { name: "View on order" }).getAttribute("href")).toBe(
      "/filament/spools?ordered=true",
    );
  },
);

test("an invalidated destination cannot be submitted after its place is removed", async () => {
  const changed = Promise.withResolvers<() => void>();
  const { user, api } = await arrival(
    {},
    {
      beforeMount(api) {
        const stream = api.stream("/api/filament/events");
        changed.resolve(() => stream.send("places", { ids: [shelf.code] }));
      },
    },
  );
  await chooseShelf(user);
  api.route(PLACES, { body: { places: [], not_placed: [] } });
  (await changed.promise)();
  await pageTitle("Where will these go?");
  expect(button("Continue").disabled).toBe(true);
  expect(screen.queryByRole("radio", { name: /^Shelf A/ })).toBeNull();
});

test("a successful invoice mutation refreshes the actively observed On order list", async () => {
  const orderList = "GET /api/filament/spools/on-order";
  let saved = false;
  const { user, runtime } = await arrival({
    [IMPORT]: () => {
      saved = true;
      return imported;
    },
    [orderList]: () => ({
      body: {
        spools: saved
          ? [
              {
                id: "one",
                code: "A1AAA",
                filament: null,
                color: null,
                to_choose: "Invented",
                starting_grams: 1000,
                price: 18,
                currency: "USD",
                bought_on: null,
                seller: null,
                order_number: null,
              },
            ]
          : [],
      },
    }),
  });
  const initial = Promise.withResolvers<void>();
  const changed = Promise.withResolvers<string[]>();
  const active = runtime.watch(resource(keys.onOrder, getOnOrder), (result) => {
    if (result.status !== "ready") return;
    if (result.data.length === 0) initial.resolve();
    else changed.resolve(result.data.map((spool) => spool.code));
  });
  try {
    await initial.promise;
    await user.click(button(/^On order/));
    await user.click(button("Import on order"));
    await pageTitle("Added on order");
    expect(await changed.promise).toEqual(["A1AAA"]);
  } finally {
    active.unsubscribe();
  }
});
