import { describe, expect, test } from "bun:test";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { Suggestion } from "../data/linking";
import type { Spool } from "../data/spools";
import { custom4 } from "./custom-fixtures";
import { shelf, spool12 } from "./spool-fixtures";

const filament = { id: "elegoo-pla-sparkle", brand: "ELEGOO", name: "PLA Sparkle", material: "PLA" };

/** ELEGOO PLA Sparkle in Dark Gray, now in the catalog, for custom spool #4. */
const darkGray: Suggestion = {
  color: {
    id: "5d1c0000-0000-4000-8000-000000000001",
    name: "Dark Gray",
    hex: "#555759",
    hexes: [],
    transmission_distance: 2.9,
  },
  filament: { ...filament, diameters: [1.75], drying: null },
  spools: [4],
  rows: [
    { key: "color.hex", spool: "#4A4A4A", catalog: "#555759", spools: [4] },
    { key: "filament.bed", spool: { min: 60, max: 60 }, catalog: { min: 50, max: 60 }, spools: [4] },
    { key: "color.transmission_distance", spool: 3.2, catalog: 2.9, spools: [4] },
    { key: "size.empty_spool_weight", spool: 165, catalog: 160, spools: [4] },
  ],
};

const linked = (spool: Spool): Spool => ({
  ...spool,
  custom: false,
  history: [...spool.history, { kind: "linked", detail: {}, at: "2026-12-13T10:00:00Z" }],
});

function openSpool(spool: Spool, routes: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", `/filament/spools/${spool.number}`);
  const api = fakeApi({
    "GET /api/filament/spools/4": { body: custom4 },
    "GET /api/filament/spools/4/link": { body: darkGray },
    "GET /api/filament/spools/12": { body: spool12 },
    "POST /api/filament/spools/link": { body: { spools: [linked(custom4)] } },
    ...routes,
  });
  render(<FilamentApp />);
  return api;
}

const radio = (dialog: HTMLElement, value: string, text: string) =>
  within(within(dialog).getByRole("radiogroup", { name: value })).getByRole("radio", {
    name: text,
  }) as HTMLInputElement;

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
      "Edit",
      "Edit details",
      "Link to the catalog",
    ]);
    await user.click(screen.getByRole("menuitem", { name: "Link to the catalog" }));

    const dialog = await screen.findByRole("dialog", { name: "Link #4 Dark Gray to the catalog" });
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
      spools: [4],
      choices: [
        { key: "color.hex", spool: "#4A4A4A", catalog: "#555759", keep: "catalog" },
        { key: "filament.bed", spool: { min: 60, max: 60 }, catalog: { min: 50, max: 60 }, keep: "spool" },
        { key: "color.transmission_distance", spool: 3.2, catalog: 2.9, keep: "catalog" },
        { key: "size.empty_spool_weight", spool: 165, catalog: 160, keep: "spool" },
      ],
    });
    expect(screen.queryByRole("region", { name: /Now in the catalog/ })).toBeNull();
    expect(screen.queryByRole("button", { name: "Edit details" })).toBeNull();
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
    const dialog = await screen.findByRole("dialog", { name: "Link #4 Dark Gray to the catalog" });
    await user.click(within(dialog).getByRole("button", { name: "Link" }));
    expect(
      await within(dialog).findByText("These spools changed since you looked. Review the values again."),
    ).toBeTruthy();
  });

  test("a custom spool the catalog lacks is not offered a link", async () => {
    const user = userEvent.setup();
    openSpool(custom4, { "GET /api/filament/spools/4/link": { body: null } });
    expect(await screen.findByRole("button", { name: "Edit details" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "More ▾" }));
    expect(screen.queryByRole("menuitem", { name: "Link to the catalog" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Link to the catalog" })).toBeNull();
    expect(screen.queryByRole("region", { name: /Now in the catalog/ })).toBeNull();
  });
});

/** Custom spools #57, #58 and #61, whose beds differ from each other's. */
const batch: Suggestion = {
  ...darkGray,
  spools: [57, 58, 61],
  rows: [
    { key: "filament.bed", spool: { min: 60, max: 60 }, catalog: { min: 50, max: 60 }, spools: [57, 58] },
    { key: "filament.bed", spool: { min: 55, max: 55 }, catalog: { min: 50, max: 60 }, spools: [61] },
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
    expect(within(strip).getByText("#57, #58 and #61, ELEGOO PLA Sparkle · Dark Gray")).toBeTruthy();
    await user.click(within(strip).getByRole("button", { name: "Review and link" }));
    const dialog = await screen.findByRole("dialog", { name: "Link #57, #58 and #61 Dark Gray to the catalog" });
    const beds = within(dialog).getAllByRole("radiogroup", { name: "Bed" });
    expect(beds).toHaveLength(2);
    expect(within(beds[0] as HTMLElement).getByRole("radio", { name: "50–60 °C" })).toBeTruthy();
    expect(within(beds[1] as HTMLElement).getByRole("radio", { name: "55 °C on #61" })).toBeTruthy();
    expect(within(dialog).getByText("These spools")).toBeTruthy();
    await user.click(within(beds[0] as HTMLElement).getByRole("radio", { name: "60 °C on #57, #58" }));
    await user.click(within(dialog).getByRole("button", { name: "Link" }));

    await waitFor(() => expect(screen.queryByRole("region", { name: /now in the catalog/ })).toBeNull());
    expect(api.sent("POST", "/api/filament/spools/link")[0]?.body).toMatchObject({
      spools: [57, 58, 61],
      choices: [{ keep: "spool" }, { keep: "catalog" }],
    });
    expect(await screen.findByRole("button", { name: "In stock · 4" })).toBeTruthy();
  });
});
