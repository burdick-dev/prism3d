import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { Spool } from "../data/spools";
import { spool12 } from "./spool-fixtures";

const PATH = "/api/filament/spools/K7Q2M";

async function open(spool: Spool, routes: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", "/filament/spools/K7Q2M");
  const api = fakeApi({ [`GET ${PATH}`]: { body: spool }, ...routes });
  render(<FilamentApp />);
  await screen.findByRole("heading", { level: 1, name: "Aqua Blue" });
  return { api, user: userEvent.setup() };
}

const reading = () => screen.getByRole("region", { name: "Weight" }).querySelector(".spool-reading")?.textContent;

describe("updating a spool's weight", () => {
  test("a scale reading saves, and the page shows what is left", async () => {
    const weighed = { ...spool12, remaining_grams: 600 };
    const { api, user } = await open(spool12, { [`POST ${PATH}/weight`]: { body: weighed } });

    await user.click(screen.getByRole("button", { name: "Update weight" }));
    expect(document.activeElement).toBe(screen.getByLabelText("Scale reading, with the spool"));
    await user.type(screen.getByLabelText("Scale reading, with the spool"), "745");
    await user.click(within(screen.getByRole("form", { name: "Update weight" })).getByRole("button", { name: "Save" }));

    expect(api.sent("POST", `${PATH}/weight`)[0]?.body).toEqual({ scale_grams: 745 });
    expect(reading()).toBe("600 g left of 1,000 g · 60%");
  });

  test("both fields at once are refused before anything is sent", async () => {
    const { api, user } = await open(spool12);

    await user.type(screen.getByLabelText("Scale reading, with the spool"), "745");
    await user.type(screen.getByLabelText("Or set what is left"), "600");
    await user.click(within(screen.getByRole("form", { name: "Update weight" })).getByRole("button", { name: "Save" }));

    expect(screen.getByRole("alert").textContent).toBe("Give the scale reading or what is left, not both.");
    expect(api.sent("POST", `${PATH}/weight`)).toEqual([]);
  });

  test("a refill with no holder is weighed as filament only and is put on a reusable spool", async () => {
    const refill: Spool = { ...spool12, bought_as: "refill", holder: null, remaining_grams: 1000 };
    const bambu = { id: "bambu", name: "Bambu reusable spool", empty_grams: 250 };
    const onSpool: Spool = { ...refill, holder: { kind: "reusable", ...bambu } };
    const { api, user } = await open(refill, {
      "GET /api/filament/reusable-spools": { body: { reusable_spools: [bambu] } },
      [`PUT ${PATH}/holder`]: { body: onSpool },
    });
    expect(screen.getByLabelText("Scale reading, filament only")).toBeTruthy();
    expect(screen.getByText("None yet: bought as a refill")).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Put on a reusable spool" }));
    const dialog = screen.getByRole("dialog", {
      name: "Put spool K7Q2M (Polymaker PolyTerra PLA Aqua Blue) on a reusable spool",
    });
    await user.click(await within(dialog).findByRole("radio", { name: /Bambu reusable spool/ }));
    expect(within(dialog).getByText(/on the scale 1,250 g/)).toBeTruthy();
    await user.click(within(dialog).getByRole("button", { name: "Put on spool" }));

    expect(api.sent("PUT", `${PATH}/holder`)[0]?.body).toEqual({ reusable_spool_id: "bambu" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByText("Bambu reusable spool · 250 g empty")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Update weight" })).toBeTruthy();
  });
});

describe("editing and finishing with a spool", () => {
  test("Edit shows how it was bought without changing it, and saves the rest", async () => {
    const edited = { ...spool12, seller: "Bambu Lab store", order_number: "W-998" };
    const { api, user } = await open(spool12, { [`PATCH ${PATH}`]: { body: edited } });

    await user.click(
      within(screen.getByRole("region", { name: "Purchase details" })).getByRole("button", { name: "Edit" }),
    );
    const dialog = screen.getByRole("dialog", { name: "Edit purchase · Aqua Blue" });
    expect(within(dialog).getByText("Purchased as").textContent).toBe("Purchased as Spool");
    expect(within(dialog).queryByRole("button", { name: "Refill" })).toBeNull();
    const seller = within(dialog).getByLabelText("Purchased from");
    await user.clear(seller);
    await user.type(seller, "Bambu Lab store");
    const order = within(dialog).getByRole("textbox", { name: "Purchase order number" }) as HTMLInputElement;
    expect(order.value).toBe("112-4471");
    await user.clear(order);
    await user.type(order, " W-998 ");
    await user.click(within(dialog).getByRole("button", { name: "Save" }));

    expect(api.sent("PATCH", PATH)[0]?.body).toMatchObject({
      starting_weight_grams: 1000,
      empty_spool_weight_grams: 145,
      seller: "Bambu Lab store",
      order_number: "W-998",
      price: 24.99,
      currency: "USD",
    });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(within(screen.getByRole("region", { name: "Purchase details" })).getByText("Bambu Lab store")).toBeTruthy();
    expect(within(screen.getByRole("region", { name: "Purchase details" })).getByText("W-998")).toBeTruthy();
  });

  test("archiving with filament left asks why", async () => {
    const archived = { ...spool12, archived_at: "2026-12-11T09:00:00Z", archive_reason: "damaged" };
    const { api, user } = await open(spool12, { [`POST ${PATH}/archive`]: { body: archived } });

    await user.click(
      within(screen.getByRole("region", { name: "Purchase details" })).getByRole("button", { name: "Edit" }),
    );
    const dialog = screen.getByRole("dialog");
    const finished = within(dialog).getByText("Finished with it");
    expect(finished.closest("details")?.open).toBe(false);
    await user.click(finished);
    expect(finished.closest("details")?.open).toBe(true);
    await user.click(within(dialog).getByRole("button", { name: "Archive" }));
    expect(within(dialog).getByRole("alert").textContent).toContain("Choose why it is leaving");
    // Outside the fold, so it stays in sight if Finished with it is folded again.
    expect(within(dialog).getByRole("alert").closest("details")).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Damaged" }));
    await user.click(within(dialog).getByRole("button", { name: "Archive" }));

    expect(api.sent("POST", `${PATH}/archive`)[0]?.body).toEqual({ reason: "damaged" });
    expect(screen.getByText("Damaged on Dec 11, 2026")).toBeTruthy();
  });

  test("not used up after all asks for the weight it has left", async () => {
    const usedUp = { ...spool12, remaining_grams: 0, archived_at: "2026-12-10T12:00:00Z", archive_reason: null };
    const { api, user } = await open(usedUp, { [`POST ${PATH}/restore`]: { body: spool12 } });

    await user.click(screen.getByRole("button", { name: "Not used up after all" }));
    await user.type(screen.getByLabelText("Or set what is left"), "640");
    await user.click(screen.getByRole("button", { name: "Put back" }));

    expect(api.sent("POST", `${PATH}/restore`)[0]?.body).toEqual({ remaining_grams: 640 });
    expect(screen.queryByText("Used up on Dec 10, 2026")).toBeNull();
    expect(screen.getByRole("button", { name: "Update weight" })).toBeTruthy();
  });

  test("delete asks first, then goes back to my spools", async () => {
    const { api, user } = await open(spool12, {
      [`DELETE ${PATH}`]: { status: 204 },
      [`GET ${PATH}/deleting`]: { body: { prints: 0, grams: 0, drying_runs: 0, tags: 1 } },
      "GET /api/filament/spools": { body: { attribution: null, counts: {}, groups: [] } },
    });

    await user.click(
      within(screen.getByRole("region", { name: "Purchase details" })).getByRole("button", { name: "Edit" }),
    );
    const edit = screen.getByRole("dialog");
    await user.click(within(edit).getByText("Finished with it"));
    expect(
      within(edit).getByText(
        "For a mistake, such as a spool added twice. Its prints and drying runs move to a spool you choose.",
      ),
    ).toBeTruthy();
    await user.click(within(edit).getByRole("button", { name: "Delete…" }));
    expect(api.sent("DELETE", PATH)).toEqual([]);
    await user.click(
      within(
        await screen.findByRole("alertdialog", { name: "Delete spool K7Q2M (Polymaker PolyTerra PLA Aqua Blue)?" }),
      ).getByRole("button", {
        name: "Delete spool",
      }),
    );

    expect(api.sent("DELETE", PATH)).toHaveLength(1);
    expect(window.location.pathname).toBe("/filament/spools");
  });
});

describe("a spool whose empty weight is not known", () => {
  test("takes what is left, and Edit asks for its empty weight", async () => {
    const unknown: Spool = { ...spool12, holder: null };
    const { api, user } = await open(unknown, {
      [`POST ${PATH}/weight`]: { body: { ...unknown, remaining_grams: 500 } },
    });

    expect(screen.getByText("Its own spool · empty weight not known")).toBeTruthy();
    expect(screen.queryByLabelText(/^Scale reading/)).toBeNull();
    await user.click(screen.getByRole("button", { name: "Update weight" }));
    expect(document.activeElement).toBe(screen.getByLabelText("What is left"));
    await user.type(screen.getByLabelText("What is left"), "500");
    await user.click(within(screen.getByRole("form", { name: "Update weight" })).getByRole("button", { name: "Save" }));
    expect(api.sent("POST", `${PATH}/weight`)[0]?.body).toEqual({ remaining_grams: 500 });

    await user.click(
      within(screen.getByRole("region", { name: "Purchase details" })).getByRole("button", { name: "Edit" }),
    );
    expect(within(screen.getByRole("dialog")).getByLabelText("Empty spool")).toBeTruthy();
  });
});

describe("Edit purchase refusals", () => {
  test("Edit purchase asks for the price as a number when it is not one", async () => {
    const { api, user } = await open(spool12);

    await user.click(
      within(screen.getByRole("region", { name: "Purchase details" })).getByRole("button", { name: "Edit" }),
    );
    const dialog = screen.getByRole("dialog", { name: "Edit purchase · Aqua Blue" });
    const price = within(dialog).getByRole("textbox", { name: "Price" });
    await user.clear(price);
    await user.type(price, "cheap");
    await user.click(within(dialog).getByRole("button", { name: "Save" }));

    expect(within(dialog).getByText("Enter the price as a number, such as 24.99.")).toBeTruthy();
    expect(api.sent("PATCH", PATH)).toEqual([]);
  });
});
