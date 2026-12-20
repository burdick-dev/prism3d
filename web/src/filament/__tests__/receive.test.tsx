import { afterEach, describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import { navigate } from "../data/location";
import { keys, refresh } from "../data/query";
import { Received } from "../receive/receipt";
import { jade, ocean, other, routes } from "./on-order-fixtures";
import { AMS, CABINET, SHELF_A } from "./place-fixtures";

const RECEIVE = "POST /api/filament/spools/receive";

function open(path: string, more: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", path);
  const api = fakeApi({ ...routes, ...more });
  render(<FilamentApp />);
  return { api, user: userEvent.setup() };
}

/** The tab With labels opens, standing in for the browser's. */
const real = window.open;
const opened: { location: { href: string }; close: () => void; closed: boolean }[] = [];
function fakeTab() {
  window.open = (() => {
    const tab = { location: { href: "" }, closed: false, close: () => Object.assign(tab, { closed: true }) };
    opened.push(tab);
    return tab;
  }) as unknown as typeof window.open;
}
afterEach(() => {
  window.open = real;
  opened.length = 0;
});

const card = (name: string) => screen.getByRole("region", { name });

describe("Receive", () => {
  test("one spool goes to a spot on a shelf, with its label (Figma 729:281, 729:283, 729:285)", async () => {
    fakeTab();
    // Another store's order with the same number is not this order.
    const elsewhere = { ...other, seller: "Polymaker", order_number: "BL-10482" };
    const { api, user } = open("/filament/receive?spools=p7q3k", {
      [RECEIVE]: { body: { received: ["P7Q3K"] } },
      "GET /api/filament/spools/on-order": { body: { spools: [jade, ocean, elsewhere] } },
    });

    expect(await screen.findByRole("heading", { level: 1, name: "Receive a spool" })).toBeTruthy();
    const place = await screen.findByRole("region", { name: "P7Q3K · Choose a place" });
    expect(screen.getByText("Choosing a place does not receive the spool until you confirm.")).toBeTruthy();
    expect(within(place).getByRole("radio", { name: "Holding", checked: true })).toBeTruthy();
    await user.click(within(place).getByRole("radio", { name: /^Shelf A/ }));
    const picker = within(place).getByRole("region", { name: "Spot in Shelf A" });
    await user.click(within(within(picker).getByRole("group", { name: "Column" })).getByRole("button", { name: "2" }));
    // A column needs its row, so it is never dropped.
    expect(within(place).getByRole("button", { name: "Continue" }).hasAttribute("disabled")).toBe(true);
    await user.click(within(within(picker).getByRole("group", { name: "Row" })).getByRole("button", { name: "1" }));
    await user.click(within(place).getByRole("button", { name: "Continue" }));

    expect(screen.getByRole("heading", { level: 1, name: "Confirm receipt" })).toBeTruthy();
    const confirm = card("Receive P7Q3K");
    expect(within(confirm).getByText("Shelf A · Column 2, row 1")).toBeTruthy();
    expect(
      within(confirm).getByText(
        "Confirming moves this roll into stock. If its filament is unknown, AMS still skips it.",
      ),
    ).toBeTruthy();
    const purchase = screen.getByRole("complementary", { name: "Purchase details" });
    expect(within(purchase).getByText("BL-10482")).toBeTruthy();
    expect(within(purchase).getByText("USD")).toBeTruthy();
    const reads = api.sent("GET", "/api/filament/spools/on-order").length;
    await user.click(within(confirm).getByRole("button", { name: "With labels" }));

    expect(await screen.findByRole("heading", { level: 1, name: "Spool received" })).toBeTruthy();
    // The list is read again, so On order no longer has the spool.
    await waitFor(() => expect(api.sent("GET", "/api/filament/spools/on-order").length).toBeGreaterThan(reads));
    expect(api.sent("POST", "/api/filament/spools/receive")[0]?.body).toEqual({
      spools: ["P7Q3K"],
      to: { place: SHELF_A, column: 2, row: 1 },
    });
    const label = "/api/filament/labels/spools/P7Q3K.png?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=chamber";
    expect(opened[0]?.location.href).toBe(label);
    const done = card("P7Q3K is now in stock");
    expect(within(done).getByText("Shelf A · Column 2, row 1")).toBeTruthy();
    expect(
      within(done).getByText(
        "Only P7Q3K was received. 1 other roll on this order stays out of stock until you receive it.",
      ),
    ).toBeTruthy();
    expect(within(done).getByRole("link", { name: "Label for P7Q3K" }).getAttribute("href")).toBe(label);
    expect(within(done).getByRole("link", { name: "View My spools" }).getAttribute("href")).toBe("/filament/spools");
    expect(within(done).getByRole("link", { name: "Choose filament" }).getAttribute("href")).toBe(
      "/filament/spools/P7Q3K?choose",
    );
  });

  test("several spools go to one place without labels; only one could take an AMS position", async () => {
    fakeTab();
    const { api, user } = open("/filament/receive?spools=J4DWT,Z8RTM", {
      [RECEIVE]: { body: { received: ["J4DWT", "Z8RTM"] } },
    });

    const place = await screen.findByRole("region", { name: "J4DWT, Z8RTM · Choose a place" });
    await user.click(within(place).getByRole("radio", { name: /^H2D Workshop A/ }));
    expect(within(place).queryByRole("region", { name: /Position/ })).toBeNull();
    await user.click(within(place).getByRole("radio", { name: /^Dry cabinet/ }));
    const picker = within(place).getByRole("region", { name: "Spot in Dry cabinet" });
    expect(within(picker).queryByRole("group", { name: "Column" })).toBeNull();
    await user.click(within(place).getByRole("button", { name: "Continue" }));
    const confirm = card("Receive 2 spools");
    expect(within(confirm).getByText("Dry cabinet")).toBeTruthy();
    expect(within(confirm).getByText("Confirming moves these rolls into stock.")).toBeTruthy();
    await user.click(within(confirm).getByRole("button", { name: "Without labels" }));

    const done = await screen.findByRole("region", { name: "2 spools are now in stock" });
    expect(api.sent("POST", "/api/filament/spools/receive")[0]?.body).toEqual({
      spools: ["J4DWT", "Z8RTM"],
      to: { place: CABINET },
    });
    expect(opened).toHaveLength(0);
    expect(
      within(done).getByText(
        "Only 2 spools were received. 1 other roll on this order stays out of stock until you receive it.",
      ),
    ).toBeTruthy();
    expect(within(done).queryByRole("link", { name: /^Label for/ })).toBeNull();
    expect(within(done).queryByRole("link", { name: "Choose filament" })).toBeNull();
  });
});

describe("Receive, when it cannot go on", () => {
  test("one spool can take an AMS position; a refusal says why and Change place goes back", async () => {
    fakeTab();
    const refusal = "It has 4 positions.";
    const { api, user } = open("/filament/receive?spools=Z8RTM", {
      [RECEIVE]: { status: 422, body: { error: refusal } },
    });

    const place = await screen.findByRole("region", { name: "Z8RTM · Choose a place" });
    await user.click(within(place).getByRole("radio", { name: /^H2D Workshop A/ }));
    const picker = within(place).getByRole("region", { name: /H2D Workshop A/ });
    await user.click(within(picker).getByRole("button", { name: "3" }));
    await user.click(within(place).getByRole("button", { name: "Continue" }));
    const confirm = card("Receive Z8RTM");
    expect(within(confirm).getByText("H2D Workshop A · Position 3")).toBeTruthy();
    // Nothing is known about this purchase.
    expect(
      within(screen.getByRole("complementary", { name: "Purchase details" })).queryAllByRole("definition"),
    ).toHaveLength(0);
    await user.click(within(confirm).getByRole("button", { name: "With labels" }));

    expect(await within(confirm).findByText(refusal)).toBeTruthy();
    expect(api.sent("POST", "/api/filament/spools/receive")[0]?.body).toEqual({
      spools: ["Z8RTM"],
      to: { place: AMS, position: 3 },
    });
    expect(opened[0]?.closed).toBe(true);
    await user.click(within(confirm).getByRole("button", { name: "Change place" }));
    expect(screen.getByRole("region", { name: "Z8RTM · Choose a place" })).toBeTruthy();
  });
  test("Cancel goes back to On order from either step", async () => {
    const { api, user } = open("/filament/receive?spools=J4DWT");

    const place = await screen.findByRole("region", { name: "J4DWT · Choose a place" });
    expect(within(place).getByRole("link", { name: "Cancel" }).getAttribute("href")).toBe(
      "/filament/spools?ordered=true",
    );
    await user.click(within(place).getByRole("radio", { name: /^Rack C/ }));
    await user.click(within(place).getByRole("button", { name: "Continue" }));
    await user.click(within(card("Receive J4DWT")).getByRole("button", { name: "Cancel" }));

    await waitFor(() => expect(window.location.pathname).toBe("/filament/spools"));
    expect(window.location.search).toBe("?ordered=true");
    expect(api.sent("POST", "/api/filament/spools/receive")).toHaveLength(0);
  });

  test("a spool no longer on order, or none named, says so", async () => {
    open("/filament/receive?spools=J4DWT,K7Q2M");
    expect(await screen.findByText("K7Q2M is not on order. It may have been received already.")).toBeTruthy();
    expect(screen.getByRole("link", { name: "Go to On order" }).getAttribute("href")).toBe(
      "/filament/spools?ordered=true",
    );
  });

  test("an address that names no spool says so", async () => {
    open("/filament/receive");
    expect(await screen.findByText("No spool on order was chosen to receive.")).toBeTruthy();
  });

  test("places that cannot be read, or none yet, say so", async () => {
    open("/filament/receive?spools=J4DWT", { "GET /api/filament/places": { status: 500 } });
    expect(await screen.findByText("The places could not be read. Reload the page to try again.")).toBeTruthy();
  });

  test("with no places yet, a spool can still be received into Holding", async () => {
    const { api, user } = open("/filament/receive?spools=J4DWT", {
      "GET /api/filament/places": { body: { places: [], not_placed: [] } },
      [RECEIVE]: { body: { received: ["J4DWT"] } },
    });
    expect(await screen.findByRole("radio", { name: "Holding", checked: true })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Continue" }));
    const confirm = within(card("Receive J4DWT"));
    expect(confirm.getByText("Holding")).toBeTruthy();
    await user.click(confirm.getByRole("button", { name: "Without labels" }));
    const done = await screen.findByRole("region", { name: "J4DWT is now in stock" });
    expect(within(done).getByText("Holding")).toBeTruthy();
    expect(api.sent("POST", "/api/filament/spools/receive")[0]?.body).toEqual({
      spools: ["J4DWT"],
      to: { place: null },
    });
  });

  test("spools on order that cannot be read say so", async () => {
    open("/filament/receive?spools=J4DWT", { "GET /api/filament/spools/on-order": { status: 500 } });
    expect(
      await screen.findByText("The spools on order could not be read. Reload the page to try again."),
    ).toBeTruthy();
  });
});

describe("Spool received", () => {
  test("counts the rolls still on order, and says nothing when none is", () => {
    const { rerender } = render(<Received spools={[jade]} place="Shelf A" waiting={2} labels={false} />);
    expect(
      screen.getByText(
        "Only J4DWT was received. 2 other rolls on this order stay out of stock until you receive them.",
      ),
    ).toBeTruthy();

    rerender(<Received spools={[jade]} place="Shelf A" waiting={0} labels={false} />);
    expect(screen.queryByText(/^Only /)).toBeNull();
  });
});

describe("Receive, when things change under it", () => {
  test("a place removed while confirming asks for another", async () => {
    const { user } = open("/filament/receive?spools=J4DWT");
    const place = await screen.findByRole("region", { name: "J4DWT · Choose a place" });
    await user.click(within(place).getByRole("radio", { name: /^Rack C/ }));
    await user.click(within(place).getByRole("button", { name: "Continue" }));
    fakeApi({ ...routes, "GET /api/filament/places": { body: { places: [], not_placed: [] } } });
    await act(async () => {
      await refresh(keys.places);
    });

    expect(await screen.findByText("The place you chose is no longer there.")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Choose another place" }));
    expect(screen.getByRole("region", { name: "J4DWT · Choose a place" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Continue" })).toHaveProperty("disabled", true);
    await user.click(screen.getByRole("radio", { name: "Holding" }));
    await user.click(screen.getByRole("button", { name: "Continue" }));
    expect(within(card("Receive J4DWT")).getByText("Holding")).toBeTruthy();
  });

  test("another address starts over, not with the last receipt", async () => {
    const { user } = open("/filament/receive?spools=J4DWT", { [RECEIVE]: { body: { received: ["J4DWT"] } } });
    const place = await screen.findByRole("region", { name: "J4DWT · Choose a place" });
    await user.click(within(place).getByRole("radio", { name: /^Rack C/ }));
    await user.click(within(place).getByRole("button", { name: "Continue" }));
    await user.click(within(card("Receive J4DWT")).getByRole("button", { name: "Without labels" }));
    await screen.findByRole("region", { name: "J4DWT is now in stock" });

    act(() => navigate("/filament/receive?spools=Z8RTM"));
    expect(await screen.findByRole("region", { name: "Z8RTM · Choose a place" })).toBeTruthy();
  });
});
