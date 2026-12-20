import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { Suggestion } from "../data/linking";
import { custom4 } from "./custom-fixtures";
import { darkGray, openSpool, radio, sparkleCard, sparklePage } from "./link-fixtures";
import { shelf } from "./spool-fixtures";

describe("linking a custom spool the catalog now has", () => {
  test("the spool page suggests the link, and the dialog keeps the values chosen (Figma 298:2970, 299:3038)", async () => {
    const user = userEvent.setup();
    const api = openSpool(custom4);

    const strip = await screen.findByRole("region", { name: "Now in the catalog: ELEGOO PLA Sparkle · Dark Gray" });
    expect(within(strip).getByText("Linking shows each value that differs, so you choose which to keep.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Link to the catalog" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "More ▾" }));
    expect(screen.getAllByRole("menuitem").map((item) => item.textContent)).toEqual([
      "Add another like this",
      "Edit purchase",
      "Edit filament",
      "Link to the catalog",
    ]);
    await user.click(screen.getByRole("menuitem", { name: "Link to the catalog" }));

    const dialog = await screen.findByRole("dialog", {
      name: "Link spool D4GKR (ELEGOO PLA Sparkle Dark Gray) to the catalog",
    });
    expect(within(dialog).getByText("ELEGOO PLA Sparkle · Dark Gray, now in the catalog")).toBeTruthy();
    expect(
      within(dialog)
        .getAllByRole("radiogroup")
        .map((group) => group.getAttribute("aria-label")),
    ).toEqual(["Hex", "Bed", "TD", "Empty spool"]);
    expect(radio(dialog, "Bed", "50–60 °C").checked).toBe(true);
    expect(radio(dialog, "Hex", "#555759").checked).toBe(true);
    expect(radio(dialog, "Empty spool", "165 g").checked).toBe(false);
    await user.click(radio(dialog, "Bed", "60 °C"));
    await user.click(radio(dialog, "Empty spool", "165 g"));
    await user.click(within(dialog).getByRole("button", { name: "Link" }));

    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(api.sent("POST", "/api/filament/spools/link")[0]?.body).toEqual({
      color_id: darkGray.color.id,
      spools: ["D4GKR"],
      choices: [
        { key: "color.hex", spool: "#4A4A4A", catalog: "#555759", keep: "catalog" },
        { key: "filament.bed", spool: { min: 60, max: 60 }, catalog: { min: 50, max: 60 }, keep: "spool" },
        { key: "color.transmission_distance", spool: 3.2, catalog: 2.9, keep: "catalog" },
        { key: "size.empty_spool_weight", spool: 165, catalog: 160, keep: "spool" },
      ],
    });
    expect(screen.queryByRole("region", { name: /Now in the catalog/ })).toBeNull();
    expect(screen.queryByRole("button", { name: "Edit filament" })).toBeNull();
  });

  test("a refused link says why and leaves the dialog open", async () => {
    const user = userEvent.setup();
    openSpool(custom4, {
      "POST /api/filament/spools/link": {
        status: 409,
        body: { error: "These spools changed since you looked. Review the values again." },
      },
    });
    await user.click(await screen.findByRole("button", { name: "Review and link" }));
    const dialog = await screen.findByRole("dialog", {
      name: "Link spool D4GKR (ELEGOO PLA Sparkle Dark Gray) to the catalog",
    });
    await user.click(within(dialog).getByRole("button", { name: "Link" }));
    expect(
      await within(dialog).findByText("These spools changed since you looked. Review the values again."),
    ).toBeTruthy();
  });
});

describe("linking a custom spool no catalog color matched", () => {
  test("a custom spool no color matched finds one, and links to it with the values chosen (Figma 321:3152)", async () => {
    const user = userEvent.setup();
    const api = openSpool(custom4, {
      "GET /api/filament/spools/D4GKR/link": ({ query }) => ({
        body: query === `?color=${darkGray.color.id}` ? darkGray : null,
      }),
      "GET /api/filament/catalog/filaments": { body: { total: 1, filaments: [sparkleCard], attribution: null } },
      "GET /api/filament/catalog/filaments/elegoo-pla-sparkle": { body: sparklePage },
    });
    expect(await screen.findByRole("button", { name: "Edit filament" })).toBeTruthy();
    expect(screen.queryByRole("region", { name: /Now in the catalog/ })).toBeNull();
    await user.click(screen.getByRole("button", { name: "More ▾" }));
    await user.click(screen.getByRole("menuitem", { name: "Link to the catalog" }));

    const search = await screen.findByRole("dialog", {
      name: "Link spool D4GKR (ELEGOO PLA Sparkle Dark Gray) to the catalog",
    });
    expect(within(search).getByText("ELEGOO PLA Sparkle · Dark Gray · custom spool")).toBeTruthy();
    const next = within(search).getByRole("button", { name: "Next" }) as HTMLButtonElement;
    expect(next.disabled).toBe(true);
    await user.type(within(search).getByRole("combobox", { name: "Catalog filament" }), "sparkle");
    await user.click(await within(search).findByRole("option", { name: /ELEGOO PLA Sparkle/ }));
    const colors = await within(search).findByRole("radiogroup", { name: "Color" });
    const gray = within(colors).getByRole("radio", { name: /Dark Gray/ }) as HTMLInputElement;
    expect(
      within(colors)
        .getAllByRole("radio")
        .some((radio) => (radio as HTMLInputElement).checked),
    ).toBe(false);
    expect(next.disabled).toBe(true);
    await user.click(gray);
    expect(next.disabled).toBe(false);
    await user.click(next);

    const dialog = await screen.findByRole("dialog", {
      name: "Link spool D4GKR (ELEGOO PLA Sparkle Dark Gray) to the catalog",
    });
    await user.click(radio(dialog, "Bed", "60 °C"));
    await user.click(within(dialog).getByRole("button", { name: "Link" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(api.sent("POST", "/api/filament/spools/link")[0]?.body).toMatchObject({
      color_id: darkGray.color.id,
      spools: ["D4GKR"],
      choices: [{ keep: "catalog" }, { keep: "spool" }, { keep: "catalog" }, { keep: "catalog" }],
    });
    expect(screen.queryByRole("button", { name: "Edit filament" })).toBeNull();
  });
});

/** Custom spools N5RKA, Q5DMX and T6WAE, whose beds differ from each other's. */
const batch: Suggestion = {
  ...darkGray,
  spools: ["N5RKA", "Q5DMX", "T6WAE"],
  rows: [
    { key: "filament.bed", spool: { min: 60, max: 60 }, catalog: { min: 50, max: 60 }, spools: ["N5RKA", "Q5DMX"] },
    { key: "filament.bed", spool: { min: 55, max: 55 }, catalog: { min: 50, max: 60 }, spools: ["T6WAE"] },
  ],
};

describe("My spools' custom spools the catalog now has", () => {
  test("one strip links them together, a row for each value they have (Figma 299:3089)", async () => {
    const user = userEvent.setup();
    window.history.replaceState(null, "", "/filament/spools");
    let linkedYet = false;
    const api = fakeApi({
      "GET /api/filament/spools": () => ({
        body: linkedYet ? { ...shelf, counts: { ...shelf.counts, spools: 4 } } : shelf,
      }),
      "GET /api/filament/spools/links": () => ({ body: linkedYet ? [] : [batch] }),
      "POST /api/filament/spools/link": () => {
        linkedYet = true;
        return { body: { spools: [] } };
      },
    });
    render(<FilamentApp />);

    const strip = await screen.findByRole("region", { name: "3 custom spools are now in the catalog" });
    expect(within(strip).getByText("N5RKA, Q5DMX and T6WAE, ELEGOO PLA Sparkle · Dark Gray")).toBeTruthy();
    await user.click(within(strip).getByRole("button", { name: "Review and link" }));
    const dialog = await screen.findByRole("dialog", {
      name: "Link spools N5RKA, Q5DMX and T6WAE (ELEGOO PLA Sparkle Dark Gray) to the catalog",
    });
    const beds = within(dialog).getAllByRole("radiogroup", { name: "Bed" });
    expect(beds).toHaveLength(2);
    expect(within(beds[0] as HTMLElement).getByRole("radio", { name: "50–60 °C" })).toBeTruthy();
    expect(within(beds[1] as HTMLElement).getByRole("radio", { name: "55 °C on T6WAE" })).toBeTruthy();
    expect(within(dialog).getByText("These spools")).toBeTruthy();
    await user.click(within(beds[0] as HTMLElement).getByRole("radio", { name: "60 °C on N5RKA, Q5DMX" }));
    await user.click(within(dialog).getByRole("button", { name: "Link" }));

    await waitFor(() => expect(screen.queryByRole("region", { name: /now in the catalog/ })).toBeNull());
    expect(api.sent("POST", "/api/filament/spools/link")[0]?.body).toMatchObject({
      spools: ["N5RKA", "Q5DMX", "T6WAE"],
      choices: [{ keep: "spool" }, { keep: "catalog" }],
    });
    // The list is read again: the Spools tile counts every spool the service now has.
    expect(await screen.findByRole("button", { name: "Spools 4" })).toBeTruthy();
  });
});
