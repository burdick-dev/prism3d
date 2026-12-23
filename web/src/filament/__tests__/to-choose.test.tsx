import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, fireEvent, render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { InvoiceColor } from "../data/invoice";
import type { Spool } from "../data/spools";
import { attribution } from "./fixtures";
import { darkGray, sparkleCard, sparklePage } from "./link-fixtures";
import { listed, shelf, spool12 } from "./spool-fixtures";

/** Spool P7Q3K: sold as Ocean Blue, which no catalog color matched. */
const ocean: Spool = {
  ...spool12,
  id: "spool-7",
  code: "P7Q3K",
  custom: false,
  color: null,
  filament: null,
  datasheet: [],
  to_choose: "Ocean Blue",
  seller: "Bambu Lab",
  order_number: "BL-10482",
  price: "24.00",
};

/** P7Q3K once its filament is chosen: ELEGOO PLA Sparkle in Dark Gray. */
const chosen: Spool = {
  ...ocean,
  to_choose: null,
  color: darkGray.color,
  filament: { ...darkGray.filament, density: 1.24 },
  history: [...ocean.history, { kind: "linked", detail: { chosen: true }, at: "2026-12-19T10:00:00Z" }],
};

const sparkle: InvoiceColor = {
  id: darkGray.color.id,
  filament_id: "elegoo-pla-sparkle",
  brand: "ELEGOO",
  filament: "PLA Sparkle",
  material: "PLA",
  color: "Dark Gray",
  hex: "#555759",
};

const jade: InvoiceColor = {
  id: "jade",
  filament_id: "bambu-pla-basic",
  brand: "Bambu Lab",
  filament: "PLA Basic",
  material: null,
  color: "Jade White",
  hex: null,
};

function open(path: string, routes: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", path);
  const api = fakeApi({
    "GET /api/filament/spools/P7Q3K": { body: ocean },
    "GET /api/filament/spools/P7Q3K/choices": {
      body: { name: "Ocean Blue", candidates: [sparkle, jade], attribution },
    },
    "POST /api/filament/spools/link": { body: { spools: [chosen] } },
    "GET /api/filament/catalog/filaments": { body: { total: 1, filaments: [sparkleCard], attribution: null } },
    "GET /api/filament/catalog/filaments/elegoo-pla-sparkle": { body: sparklePage },
    ...routes,
  });
  render(<FilamentApp />);
  return api;
}

describe("a spool whose filament is to be chosen", () => {
  test("its page says so and Choose filament links one of its matches (Figma 729:269, 729:271, 729:273)", async () => {
    const user = userEvent.setup();
    const api = open("/filament/spools/P7Q3K");

    expect(await screen.findByRole("heading", { level: 1, name: "Ocean Blue" })).toBeTruthy();
    expect(screen.getByText("Filament to be chosen · 1 kg")).toBeTruthy();
    const notice = screen.getByRole("region", { name: "Filament to be chosen" });
    expect(within(notice).getByText("AMS matching skips this roll until you choose its filament.")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "More ▾" }));
    // Nothing to copy or edit until its filament is chosen.
    expect(screen.getAllByRole("menuitem").map((item) => item.textContent)).toEqual(["Edit purchase"]);
    await user.keyboard("{Escape}");
    await user.click(within(notice).getByRole("button", { name: "Choose filament" }));

    const dialog = await screen.findByRole("dialog", { name: "Choose filament" });
    expect(within(dialog).getByText("Ocean Blue · 1 kg · spool P7Q3K")).toBeTruthy();
    const matches = await within(dialog).findByRole("region", { name: "Catalog matches" });
    expect(
      within(matches)
        .getAllByRole("button")
        .map((button) => button.textContent),
    ).toEqual(["ELEGOO PLA Sparkle · Dark GrayPLA · Select →", "Bambu Lab PLA Basic · Jade WhiteSelect →"]);
    // The catalog's credit, with its addresses as links (ADR 0016).
    expect(within(dialog).getByRole("contentinfo").textContent).toBe(attribution);
    await user.click(within(matches).getByRole("button", { name: "Select ELEGOO PLA Sparkle · Dark Gray" }));

    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(api.sent("POST", "/api/filament/spools/link")[0]?.body).toEqual({
      color_id: darkGray.color.id,
      spools: ["P7Q3K"],
    });
    expect(screen.getByRole("heading", { level: 1, name: "Dark Gray" })).toBeTruthy();
    const matched = screen.getByRole("region", { name: "Filament matched" });
    expect(matched.textContent).toBe(
      "Filament matchedELEGOO PLA Sparkle · Dark Gray. AMS matching can use this roll when it is in stock.",
    );
    expect(screen.queryByRole("region", { name: "Filament to be chosen" })).toBeNull();
  });

  test("with no likely match, the search finds its color; a refusal says why", async () => {
    const user = userEvent.setup();
    const api = open("/filament/spools/P7Q3K?choose", {
      "GET /api/filament/spools/P7Q3K/choices": { body: { name: "Ocean Blue", candidates: [] } },
      "POST /api/filament/spools/link": {
        status: 409,
        body: { error: "Spool P7Q3K is already linked to the catalog." },
      },
    });

    const dialog = await screen.findByRole("dialog", { name: "Choose filament" });
    expect(await within(dialog).findByText("The catalog has no likely match.")).toBeTruthy();
    expect(within(dialog).queryByRole("button", { name: "Find another in the catalog" })).toBeNull();
    const choose = within(dialog).getByRole("button", { name: "Choose" }) as HTMLButtonElement;
    expect(choose.disabled).toBe(true);
    await user.type(within(dialog).getByRole("combobox", { name: "Catalog filament" }), "sparkle");
    await user.click(await within(dialog).findByRole("option", { name: /ELEGOO PLA Sparkle/ }));
    const colors = await within(dialog).findByRole("radiogroup", { name: "Color" });
    await user.click(within(colors).getByRole("radio", { name: /Dark Gray/ }));
    await user.click(choose);

    expect(await within(dialog).findByText("Spool P7Q3K is already linked to the catalog.")).toBeTruthy();
    expect(api.sent("POST", "/api/filament/spools/link")[0]?.body).toEqual({
      color_id: darkGray.color.id,
      spools: ["P7Q3K"],
    });
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.getByRole("region", { name: "Filament to be chosen" })).toBeTruthy();
  });

  test("while a choice is saving, the dialog cannot be closed", async () => {
    const user = userEvent.setup();
    let answer: (value: { body: unknown }) => void = () => {};
    open("/filament/spools/P7Q3K?choose", {
      "POST /api/filament/spools/link": () => new Promise((resolve) => (answer = resolve)),
    });
    const dialog = await screen.findByRole("dialog", { name: "Choose filament" });
    await user.click(await within(dialog).findByRole("button", { name: "Select ELEGOO PLA Sparkle · Dark Gray" }));
    const cancel = within(dialog).getByRole("button", { name: "Cancel" }) as HTMLButtonElement;
    expect(cancel.disabled).toBe(true);
    // Escape, as the browser sends it to a modal dialog.
    fireEvent(dialog, new Event("cancel", { cancelable: true }));
    expect(screen.getByRole("dialog", { name: "Choose filament" })).toBeTruthy();
    await act(async () => answer({ body: { spools: [chosen] } }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.getByRole("region", { name: "Filament matched" })).toBeTruthy();
  });
});

describe("when Choose filament cannot finish", () => {
  test("a retry clears the last refusal, and a spool gone once saved says so", async () => {
    const user = userEvent.setup();
    let tries = 0;
    let answer: (value: { body: unknown }) => void = () => {};
    open("/filament/spools/P7Q3K?choose", {
      "POST /api/filament/spools/link": () => {
        tries += 1;
        if (tries === 1) return { status: 422, body: { error: "That color is not in the catalog." } };
        return new Promise((resolve) => (answer = resolve));
      },
    });
    const dialog = await screen.findByRole("dialog", { name: "Choose filament" });
    const select = await within(dialog).findByRole("button", { name: "Select ELEGOO PLA Sparkle · Dark Gray" });
    await user.click(select);
    expect(await within(dialog).findByText("That color is not in the catalog.")).toBeTruthy();
    await user.click(select);
    expect(within(dialog).queryByText("That color is not in the catalog.")).toBeNull();
    await act(async () => answer({ body: { spools: [] } }));
    expect(await within(dialog).findByText("This spool is no longer there. Go back to My spools.")).toBeTruthy();
  });

  test("a removed spool offers no Choose filament", async () => {
    open("/filament/spools/P7Q3K?choose", {
      "GET /api/filament/spools/P7Q3K": {
        body: { ...ocean, archived_at: "2026-12-18T10:00:00Z", removed_at: "2026-12-18T10:00:00Z" },
      },
    });
    expect(await screen.findByRole("heading", { level: 1, name: "Ocean Blue" })).toBeTruthy();
    expect(screen.queryByRole("region", { name: "Filament to be chosen" })).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  test("Find another in the catalog opens the search beside the matches", async () => {
    const user = userEvent.setup();
    open("/filament/spools/P7Q3K?choose");
    const dialog = await screen.findByRole("dialog", { name: "Choose filament" });
    await user.click(await within(dialog).findByRole("button", { name: "Find another in the catalog" }));
    expect(within(dialog).getByRole("combobox", { name: "Catalog filament" })).toBeTruthy();
    expect(within(dialog).getByRole("region", { name: "Catalog matches" })).toBeTruthy();
    expect(within(dialog).queryByRole("button", { name: "Find another in the catalog" })).toBeNull();
  });
});

describe("Choose filament's other ways", () => {
  test("matches that cannot be read say why, and the search stays, credited, while a choice saves", async () => {
    const user = userEvent.setup();
    let answer: (value: { status: number; body: unknown }) => void = () => {};
    open("/filament/spools/P7Q3K?choose", {
      "GET /api/filament/spools/P7Q3K/choices": {
        status: 409,
        body: { error: "This spool's filament is already chosen." },
      },
      "GET /api/filament/catalog/filaments": { body: { total: 1, filaments: [sparkleCard], attribution } },
      "GET /api/filament/catalog/filaments/elegoo-pla-sparkle": { body: { ...sparklePage, attribution } },
      "POST /api/filament/spools/link": () => new Promise((resolve) => (answer = resolve)),
    });
    const dialog = await screen.findByRole("dialog", { name: "Choose filament" });
    expect(await within(dialog).findByText("This spool's filament is already chosen.")).toBeTruthy();
    expect(within(dialog).queryByRole("region", { name: "Catalog matches" })).toBeNull();
    await user.type(within(dialog).getByRole("combobox", { name: "Catalog filament" }), "sparkle");
    // The dialog shows no matches, so the search credits the catalog (ADR 0016): first its
    // filaments, then the colors of the one picked.
    await within(dialog).findByRole("option", { name: /ELEGOO PLA Sparkle/ });
    expect(within(dialog).getByRole("contentinfo").textContent).toBe(attribution);
    await user.click(within(dialog).getByRole("option", { name: /ELEGOO PLA Sparkle/ }));
    const colors = await within(dialog).findByRole("radiogroup", { name: "Color" });
    expect((await within(dialog).findByRole("contentinfo")).textContent).toBe(attribution);
    // Searching again lists filaments under the picked one's colors, with the credit still once.
    const field = within(dialog).getByRole("combobox", { name: "Catalog filament" });
    await user.clear(field);
    await user.type(field, "sparkle");
    await within(dialog).findByRole("option", { name: /ELEGOO PLA Sparkle/ });
    expect(within(dialog).getAllByRole("contentinfo")).toHaveLength(1);
    await user.keyboard("{Escape}");
    await user.click(within(colors).getByRole("radio", { name: /Dark Gray/ }));
    await user.click(within(dialog).getByRole("button", { name: "Choose" }));

    // While it saves, and after a refusal, the search keeps the color picked.
    const gray = () => within(dialog).getByRole("radio", { name: /Dark Gray/ }) as HTMLInputElement;
    expect(gray().checked).toBe(true);
    await act(async () => answer({ status: 422, body: { error: "That color is not in the catalog." } }));
    expect(await within(dialog).findByText("That color is not in the catalog.")).toBeTruthy();
    expect(gray().checked).toBe(true);
  });

  test("My spools lists it under Filament to be chosen, with Choose a match (Figma 729:267)", async () => {
    const user = userEvent.setup();
    open("/filament/spools", {
      "GET /api/filament/spools": {
        body: {
          ...shelf,
          groups: [
            ...shelf.groups,
            {
              filament: null,
              to_choose: true,
              spools: [listed("P7Q3K", "", { color: null, to_choose: "Ocean Blue" })],
            },
          ],
        },
      },
    });
    await screen.findByRole("region", { name: "Filament to be chosen" });
    // The search finds it by what the seller called it, and leaves out the rest.
    await user.type(screen.getByRole("searchbox", { name: "Find a spool" }), "ocean");
    await waitFor(() =>
      expect(screen.getAllByRole("region").map((region) => region.getAttribute("aria-label"))).toContain(
        "Filament to be chosen",
      ),
    );
    const group = screen.getByRole("region", { name: "Filament to be chosen" });
    expect(screen.queryByRole("region", { name: "Polymaker PolyTerra PLA" })).toBeNull();
    expect(within(group).getByText("AMS matching skips these until you choose their filament")).toBeTruthy();
    expect(within(group).getByRole("link", { name: "Ocean Blue" }).getAttribute("href")).toBe("/filament/spools/P7Q3K");
    await user.click(within(group).getByRole("link", { name: "Choose a match →" }));
    expect(await screen.findByRole("dialog", { name: "Choose filament" })).toBeTruthy();
  });
});
