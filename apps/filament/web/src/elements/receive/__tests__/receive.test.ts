import { afterEach, expect, test } from "bun:test";
import { mount, screen, waitFor, within } from "../../../__tests__/fixture";
import { labelPopup, restoreLabelPopup } from "../../../add-spool/__tests__/tab";
import { ams, cabinet, jade, ocean, other, places, shelf } from "../../../receive/__tests__/fixtures";

const ordersPath = "/api/filament/spools/on-order";
const receivePath = "/api/filament/spools/receive";
const placesPath = "/api/filament/places";

function mountReceive(
  codes: string,
  routes: Parameters<typeof mount>[1] = {},
  options: Parameters<typeof mount>[2] = {},
) {
  document.body.replaceChildren();
  window.history.replaceState(null, "", `/filament/receive?spools=${codes}`);
  return mount(
    "filament-receive",
    {
      [`GET ${ordersPath}`]: { body: { spools: [jade, ocean, other] } },
      [`GET ${placesPath}`]: { body: { places, not_placed: [] } },
      [`POST ${receivePath}`]: { body: { received: codes.toUpperCase().split(",") } },
      ...routes,
    },
    { ...options, attributes: { search: `?spools=${codes}` } },
  );
}

afterEach(restoreLabelPopup);

test("one received spool takes a complete shelf spot and offers its label and missing filament action", async () => {
  const tabs = labelPopup();
  const { api, user } = await mountReceive("p7q3k", {
    [`GET ${ordersPath}`]: {
      body: { spools: [jade, ocean, { ...other, order_number: "BL-10482", seller: "Polymaker" }] },
    },
  });
  const place = within(await screen.findByRole("region", { name: "P7Q3K · Choose a place" }));
  expect(place.getByRole("radio", { name: "Holding", checked: true }).tagName).toBe("INPUT");
  await user.click(await place.findByRole("radio", { name: /^Shelf A/ }));
  const picker = within(place.getByRole("region", { name: "Spot in Shelf A" }));
  await user.click(within(picker.getByRole("group", { name: "Column" })).getByRole("button", { name: "2" }));
  const next = place.getByRole("button", { name: "Continue" });
  expect(next).toHaveProperty("disabled", true);
  await user.click(within(picker.getByRole("group", { name: "Row" })).getByRole("button", { name: "1" }));
  await user.click(next);
  expect(screen.getByRole("heading", { level: 1, name: "Confirm receipt" }).tagName).toBe("H1");
  const purchase = within(screen.getByRole("complementary", { name: "Purchase details" }));
  expect(purchase.getAllByRole("definition").map((definition) => definition.textContent)).toEqual([
    "Bambu Lab",
    "BL-10482",
    "Dec 18, 2026",
    "USD",
  ]);
  const confirm = within(screen.getByRole("region", { name: "Receive P7Q3K" }));
  await user.click(confirm.getByRole("button", { name: "With labels" }));
  const done = within(await screen.findByRole("region", { name: "P7Q3K is now in stock" }));
  expect(api.sent("POST", receivePath)[0]?.body).toEqual({
    spools: ["P7Q3K"],
    to: { place: shelf.code, column: 2, row: 1 },
  });
  const url = "/api/filament/labels/spools/P7Q3K.png?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=chamber";
  expect(tabs[0]?.location.href).toBe(url);
  expect(done.getByRole("link", { name: "Label for P7Q3K" }).getAttribute("href")).toBe(url);
  expect(done.getByRole("link", { name: "View My spools" }).getAttribute("href")).toBe("/filament/spools");
  expect(done.getByRole("link", { name: "Choose filament" }).getAttribute("href")).toBe(
    "/filament/spools/P7Q3K?choose",
  );
});

test("several spools receive into one place without labels or single-spool spots", async () => {
  const tabs = labelPopup();
  const { api, user } = await mountReceive("J4DWT,Z8RTM");
  const place = within(await screen.findByRole("region", { name: "J4DWT, Z8RTM · Choose a place" }));
  await user.click(await place.findByRole("radio", { name: /^H2D Workshop A/ }));
  expect(place.queryByRole("region", { name: /Position/ })).toBeNull();
  expect(place.queryByRole("radio", { name: /^H2D External left/ })).toBeNull();
  await user.click(place.getByRole("radio", { name: /^Dry cabinet/ }));
  const picker = within(place.getByRole("region", { name: "Spot in Dry cabinet" }));
  expect(picker.queryByRole("group", { name: "Column" })).toBeNull();
  await user.click(place.getByRole("button", { name: "Continue" }));
  await user.click(
    within(screen.getByRole("region", { name: "Receive 2 spools" })).getByRole("button", { name: "Without labels" }),
  );
  const done = within(await screen.findByRole("region", { name: "2 spools are now in stock" }));
  expect(api.sent("POST", receivePath)[0]?.body).toEqual({ spools: ["J4DWT", "Z8RTM"], to: { place: cabinet.code } });
  expect(tabs).toEqual([]);
  expect(done.queryByRole("link", { name: /^Label for/ })).toBeNull();
  expect(done.queryByRole("link", { name: "Choose filament" })).toBeNull();
});

test("a refused AMS position closes its label and can return to placement", async () => {
  const tabs = labelPopup();
  const { api, user } = await mountReceive("Z8RTM", {
    [`POST ${receivePath}`]: { status: 422, body: { error: "It has 4 positions." } },
  });
  const place = within(await screen.findByRole("region", { name: "Z8RTM · Choose a place" }));
  await user.click(await place.findByRole("radio", { name: /^H2D Workshop A/ }));
  const picker = within(place.getByRole("region", { name: "Position in H2D Workshop A" }));
  await user.click(picker.getByRole("button", { name: "3" }));
  await user.click(place.getByRole("button", { name: "Continue" }));
  const confirm = within(screen.getByRole("region", { name: "Receive Z8RTM" }));
  const purchase = within(screen.getByRole("complementary", { name: "Purchase details" }));
  expect(purchase.queryAllByRole("definition")).toEqual([]);
  await user.click(confirm.getByRole("button", { name: "With labels" }));
  expect((await confirm.findByRole("alert")).getAttribute("data-error")).toBe("receive-refused");
  expect(tabs[0]?.closed).toBe(true);
  expect(api.sent("POST", receivePath)[0]?.body).toEqual({ spools: ["Z8RTM"], to: { place: ams.code, position: 3 } });
  await user.click(confirm.getByRole("button", { name: "Change place" }));
  expect(screen.getByRole("region", { name: "Z8RTM · Choose a place" }).tagName).toBe("SECTION");
});

test("no physical places still allows Holding, and cancel from confirmation goes to On order", async () => {
  const { api, user } = await mountReceive("J4DWT", {
    [`GET ${placesPath}`]: { body: { places: [], not_placed: [] } },
  });
  const place = within(await screen.findByRole("region", { name: "J4DWT · Choose a place" }));
  expect(place.getByRole("link", { name: "Cancel" }).getAttribute("href")).toBe("/filament/spools?ordered=true");
  expect(place.getByRole("radio", { name: "Holding", checked: true }).tagName).toBe("INPUT");
  await user.click(place.getByRole("button", { name: "Continue" }));
  await user.click(
    within(screen.getByRole("region", { name: "Receive J4DWT" })).getByRole("button", { name: "Cancel" }),
  );
  expect(window.location.pathname + window.location.search).toBe("/filament/spools?ordered=true");
  expect(api.sent("POST", receivePath)).toEqual([]);
});

test("a chosen place disappearing before confirmation needs a new choice", async () => {
  let stream: { send(kind: string, data: unknown): void } | undefined;
  const { api, user } = await mountReceive(
    "J4DWT",
    {},
    {
      beforeMount(boundary) {
        stream = boundary.stream("/api/filament/events");
      },
    },
  );
  const place = within(await screen.findByRole("region", { name: "J4DWT · Choose a place" }));
  await user.click(await place.findByRole("radio", { name: /^Shelf A/ }));
  await user.click(place.getByRole("button", { name: "Continue" }));
  api.route(`GET ${placesPath}`, { body: { places: [], not_placed: [] } });
  stream?.send("places", { ids: [shelf.code] });
  const change = await screen.findByRole("button", { name: "Choose another place" });
  await user.click(change);
  expect(screen.getByRole("button", { name: "Continue" })).toHaveProperty("disabled", true);
  await user.click(screen.getByRole("radio", { name: "Holding" }));
  await user.click(screen.getByRole("button", { name: "Continue" }));
  expect(screen.getByRole("region", { name: "Receive J4DWT" }).tagName).toBe("SECTION");
});

test("a failed places read is visible and Holding remains available", async () => {
  await mountReceive("J4DWT", { [`GET ${placesPath}`]: { status: 503 } });
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("places-unread");
  expect(screen.getByRole("radio", { name: "Holding", checked: true }).tagName).toBe("INPUT");
  expect(screen.getByRole("button", { name: "Continue" })).toHaveProperty("disabled", false);
});

test("the same element resets when another spool address is supplied", async () => {
  const { element, user } = await mountReceive("J4DWT");
  await user.click(
    await within(await screen.findByRole("region", { name: "J4DWT · Choose a place" })).findByRole("button", {
      name: "Continue",
    }),
  );
  await user.click(
    within(screen.getByRole("region", { name: "Receive J4DWT" })).getByRole("button", { name: "Without labels" }),
  );
  await screen.findByRole("region", { name: "J4DWT is now in stock" });
  element.setAttribute("search", "?spools=Z8RTM");
  await waitFor(() => expect(screen.queryByRole("region", { name: "J4DWT is now in stock" })).toBeNull());
  expect(screen.getByRole("region", { name: "Z8RTM · Choose a place" }).tagName).toBe("SECTION");
});

test("missing, empty and unread orders have distinct accessible states", async () => {
  await mountReceive("K7Q2M");
  expect((await screen.findByRole("status", { name: "Spools no longer on order" })).tagName).toBe("P");
  expect(screen.getByRole("link", { name: "Go to On order" }).getAttribute("href")).toBe(
    "/filament/spools?ordered=true",
  );
  await mountReceive("");
  expect((await screen.findByRole("status", { name: "No spools chosen" })).tagName).toBe("P");
  await mountReceive("J4DWT", { [`GET ${ordersPath}`]: { status: 503 } });
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("orders-unread");
});

test("standalone offers storage rather than printers and keeps the manual filament match", async () => {
  const { user } = await mountReceive("P7Q3K", {}, { standalone: true });
  const place = within(await screen.findByRole("region", { name: "P7Q3K · Choose a place" }));
  expect((await place.findByRole("radio", { name: /^Shelf A/ })).tagName).toBe("INPUT");
  expect(place.queryByRole("radio", { name: /H2D/ })).toBeNull();
  await user.click(place.getByRole("button", { name: "Continue" }));
  await user.click(
    within(screen.getByRole("region", { name: "Receive P7Q3K" })).getByRole("button", { name: "Without labels" }),
  );
  const done = within(await screen.findByRole("region", { name: "P7Q3K is now in stock" }));
  expect(done.getByRole("link", { name: "Choose filament" }).getAttribute("href")).toBe(
    "/filament/spools/P7Q3K?choose",
  );
});
