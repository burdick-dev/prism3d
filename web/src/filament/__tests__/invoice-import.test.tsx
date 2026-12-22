// Add from invoice (#361): importing the reviewed purchase, arrived into a place or on order, all or
// nothing. The orders are invented.
import { afterEach, describe, expect, test } from "bun:test";
import { act, screen, waitFor, within } from "@testing-library/react";
import type userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { keys, queryClient, refresh } from "../data/query";
import { choose, open, REVIEW, review } from "./invoice-fixtures";
import { places, SHELF_A } from "./place-fixtures";

type User = ReturnType<typeof userEvent.setup>;

const IMPORT = "POST /api/filament/invoices/import";
const CODES = ["A1AAA", "B2BBB", "C3CCC", "D4DDD", "E5EEE"];
const imported = { status: 201, body: { spools: CODES.map((code) => ({ id: code.toLowerCase(), code })) } };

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

const title = (name: string) => screen.findByRole("heading", { level: 1, name });
const card = (name: string) => screen.getByRole("region", { name });
const aside = (name: string) => screen.getByRole("complementary", { name });
const button = (name: string | RegExp) => screen.getByRole("button", { name });

/** Reads the invoice and opens Have the spools arrived? */
async function arrival(routes: Parameters<typeof open>[0] = {}) {
  const started = await open({ [IMPORT]: imported, "GET /api/filament/places": { body: places }, ...routes });
  await choose(started.user);
  await title("Review purchase");
  await started.user.click(button("Choose arrival"));
  await title("Have the spools arrived?");
  return started;
}

/** Arrived, at column 2, row 1 of Shelf A. */
async function placed(user: User) {
  await user.click(button(/^Arrived/));
  await title("Where will these go?");
  await toShelf(user);
}

/** Column 2, row 1 of Shelf A, from Where will these go? */
async function toShelf(user: User) {
  const place = card("Choose a place");
  await user.click(within(place).getByRole("radio", { name: /^Shelf A/ }));
  const picker = within(place).getByRole("region", { name: "Spot in Shelf A" });
  await user.click(within(within(picker).getByRole("group", { name: "Column" })).getByRole("button", { name: "2" }));
  await user.click(within(within(picker).getByRole("group", { name: "Row" })).getByRole("button", { name: "1" }));
  await user.click(within(place).getByRole("button", { name: "Continue" }));
  await title("Print labels?");
}

const jade = {
  name: "PLA Basic · Jade White",
  total: 72,
  gift: false,
  bought_as: "refill",
  net_grams: 1000,
  spools: Array(4).fill({ color_id: "bambu-jade" }),
};
const ocean = { ...jade, name: "PLA Matte · Ocean Blue", total: 24, spools: [{ candidates: [] }] };

describe("Importing into Holding", () => {
  test("drops a previously chosen spot when switched back", async () => {
    const { user, api } = await arrival();
    await placed(user);
    await user.click(button("Change place"));
    await user.click(screen.getByRole("radio", { name: "Holding" }));
    await user.click(button("Continue"));
    expect(within(card("Labels are optional")).getByText("Holding")).toBeTruthy();
    await user.click(button("Without labels"));
    expect(within(card("Arrived")).getByText("Holding")).toBeTruthy();
    await user.click(button("Import spools"));
    await title("Spools imported");
    expect(api.sent("POST", "/api/filament/invoices/import")[0]?.body).toEqual({
      order: review.order,
      lines: [jade, ocean],
      to: { place: null },
    });
    expect(within(card("Added to My spools")).getByText("5 rolls added · Holding")).toBeTruthy();
  });
});

describe("Importing spools that arrived", () => {
  test("go to a place, with labels (Figma 729:250, 729:252, 729:254, 729:258, 729:263)", async () => {
    fakeTab();
    const { user, api } = await arrival();
    const purchase = aside("Purchase");
    expect(within(purchase).getByText("5 spools")).toBeTruthy();
    expect(within(purchase).getByText("USD 96.00")).toBeTruthy();
    expect(within(purchase).getByText("us000000000000000001")).toBeTruthy();
    await user.click(button("Back to review"));
    expect(await title("Review purchase")).toBeTruthy();
    await user.click(button("Choose arrival"));
    await user.click(button(/^Arrived/));
    await title("Where will these go?");
    expect(
      screen.getByText("This place applies to all imported rolls. You can move individual spools later."),
    ).toBeTruthy();
    const place = card("Choose a place");
    expect(within(place).getByRole("radio", { name: "Holding", checked: true })).toBeTruthy();
    // Five spools take no AMS position, so the AMS offers none.
    await user.click(within(place).getByRole("radio", { name: /^H2D Workshop A/ }));
    expect(within(place).queryByRole("group", { name: /Position/ })).toBeNull();
    // An external holder takes one spool, so five are not offered one.
    expect(within(place).queryByRole("radio", { name: /External left/ })).toBeNull();
    expect(within(place).getByRole("link", { name: "Cancel" }).getAttribute("href")).toBe("/filament/spools");
    await toShelf(user);
    const labels = card("Labels are optional");
    expect(within(labels).getByText("Shelf A · Column 2, row 1")).toBeTruthy();
    expect(within(aside("Purchase details")).getByText("Bambu Lab")).toBeTruthy();
    await user.click(within(labels).getByRole("button", { name: "With labels" }));

    await title("Check and import");
    const check = card("Arrived");
    expect(within(check).getByText("Shelf A · Column 2, row 1")).toBeTruthy();
    expect(within(check).getByText("Labels open after import")).toBeTruthy();
    expect(
      within(check)
        .getAllByRole("listitem")
        .map((item) => item.textContent),
    ).toEqual(["4 × PLA Basic · Jade White", "1 × To be chosen"]);
    expect(within(aside("Order details")).getByText("5 spools from Bambu Lab")).toBeTruthy();
    expect(api.sent("POST", "/api/filament/invoices/import")).toHaveLength(0);
    await user.click(within(check).getByRole("button", { name: "Import spools" }));

    await title("Spools imported");
    expect(api.sent("POST", "/api/filament/invoices/import")[0]?.body).toEqual({
      order: review.order,
      lines: [jade, ocean],
      to: { place: SHELF_A, column: 2, row: 1 },
    });
    const done = card("Added to My spools");
    expect(within(done).getByText("5 rolls added · Shelf A · Column 2, row 1")).toBeTruthy();
    expect(within(done).getAllByRole("link", { name: /^Label for/ })).toHaveLength(5);
    expect(new URL(opened[0]?.location.href ?? "", window.location.origin).pathname).toBe(
      "/api/filament/labels/spools/A1AAA.png",
    );
    // The fifth spool is the one whose filament is to be chosen.
    expect(within(done).getByRole("link", { name: "Choose filament" }).getAttribute("href")).toBe(
      "/filament/spools/E5EEE?choose",
    );
    expect(within(done).getByRole("link", { name: "View My spools" }).getAttribute("href")).toBe("/filament/spools");
    expect(within(aside("Purchase")).getByText("Bambu Lab")).toBeTruthy();
  });

  test("without labels opens none, and Back and Change place go back a step", async () => {
    fakeTab();
    const { user } = await arrival();
    await placed(user);
    await user.click(button("Change place"));
    await title("Where will these go?");
    await user.click(within(card("Choose a place")).getByRole("button", { name: "Continue" }));
    await title("Print labels?");
    await user.click(button("Without labels"));
    await title("Check and import");
    expect(screen.getByText("No labels requested")).toBeTruthy();
    await user.click(button("Back"));
    await title("Print labels?");
    await user.click(button("Without labels"));
    await user.click(button("Import spools"));

    let done = within(card("Added to My spools"));
    expect(done.queryByRole("link", { name: /^Label for/ })).toBeNull();
    expect(opened).toHaveLength(0);
    // The place the spools went to stays said, whatever the places read after.
    fakeApi({ "GET /api/filament/places": { body: { places: [], not_placed: [] } } });
    await act(async () => {
      await refresh(keys.places);
    });
    done = within(card("Added to My spools"));
    expect(done.getByText("5 rolls added · Shelf A · Column 2, row 1")).toBeTruthy();
  });
});

describe("Importing spools on order", () => {
  test("adds them with no place (Figma 729:256, 729:275)", async () => {
    fakeTab();
    const { user, api } = await arrival();
    // My spools and On order as read before, which the spools added make old.
    queryClient.setQueryData(keys.shelf, {});
    queryClient.setQueryData(keys.onOrder, []);
    await user.click(button(/^On order/));

    await title("Check and import");
    const check = card("On order");
    expect(
      within(check).getByText("No place. Excluded from stock, AMS matching, usage and drying until received."),
    ).toBeTruthy();
    await user.click(within(check).getByRole("button", { name: "Back" }));
    await title("Have the spools arrived?");
    await user.click(button(/^On order/));
    await user.click(button("Import on order"));

    await title("Added on order");
    expect(queryClient.getQueryState(keys.shelf)?.isInvalidated).toBe(true);
    expect(queryClient.getQueryState(keys.onOrder)?.isInvalidated).toBe(true);
    expect(api.sent("POST", "/api/filament/invoices/import")[0]?.body).toEqual({
      order: review.order,
      lines: [jade, ocean],
      on_order: true,
    });
    const done = card("Waiting for delivery");
    expect(within(done).getByText("5 rolls added")).toBeTruthy();
    expect(within(done).getByText("No place, stock, drying, usage or AMS matching until receipt.")).toBeTruthy();
    expect(within(done).getByRole("link", { name: "View on order" }).getAttribute("href")).toBe(
      "/filament/spools?ordered=true",
    );
    expect(opened).toHaveLength(0);
  });
});

describe("An import that fails", () => {
  test("adds nothing, and Review again keeps the review (Figma 729:260)", async () => {
    const refused = { status: 422, body: { error: "That color is not in the catalog." } };
    const { user } = await arrival({ [IMPORT]: refused });
    await user.click(button(/^On order/));
    await user.click(button("Import on order"));

    await title("Import was not saved");
    const failed = card("No spools added");
    expect(within(failed).getByText("That color is not in the catalog.")).toBeTruthy();
    expect(within(failed).getByRole("link", { name: "Discard" }).getAttribute("href")).toBe("/filament/spools");
    expect(within(aside("Selected lines")).getByText("1 × To be chosen")).toBeTruthy();
    await user.click(within(failed).getByRole("button", { name: "Review again" }));
    expect(await title("Review purchase")).toBeTruthy();
  });

  test("with no answer, may have added the spools, so offers no import again", async () => {
    const { user } = await arrival({ [IMPORT]: { status: 502, body: null } });
    await user.click(button(/^On order/));
    await user.click(button("Import on order"));

    await title("Import not confirmed");
    const unknown = card("The spools may have been added");
    expect(
      within(unknown).getByText(
        "Prism3D did not answer. Check My spools and On order before you import this invoice again.",
      ),
    ).toBeTruthy();
    expect(within(unknown).getByRole("link", { name: "View on order" }).getAttribute("href")).toBe(
      "/filament/spools?ordered=true",
    );
    expect(screen.queryByRole("button", { name: "Review again" })).toBeNull();
    expect(screen.queryByText("No spools added")).toBeNull();
  });

  test("a place removed before importing asks for another", async () => {
    const { user } = await arrival();
    await placed(user);
    fakeApi({
      [REVIEW]: { body: review },
      "GET /api/filament/places": { body: { places: places.places.slice(1), not_placed: [] } },
    });
    await act(async () => {
      await refresh(keys.places);
    });
    await waitFor(() => expect(screen.getByRole("heading", { level: 2, name: "Choose a place" })).toBeTruthy());
  });
});

describe("The review's Choose arrival", () => {
  test("waits for a spool to import", async () => {
    const nothing = { ...review, lines: [review.lines[2]], spools: 0, total: 0 };
    const started = await open({ [REVIEW]: { body: nothing } });
    await choose(started.user);
    await title("Review purchase");
    expect(button("Choose arrival").hasAttribute("disabled")).toBe(true);
  });
});
