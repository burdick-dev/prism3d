import { describe, expect, test } from "bun:test";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { Suggestion } from "../data/linking";
import { custom4 } from "./custom-fixtures";
import { darkGray, openSpool, radio, sparkleCard, sparklePage } from "./link-fixtures";

/** A reply the test sends when it chooses. */
function later<T>() {
  let send: (value: T) => void = () => {};
  const reply = new Promise<T>((resolve) => {
    send = resolve;
  });
  return { reply, send };
}

/** The same filament in Silver, another color the catalog could suggest for D4GKR. */
const silver: Suggestion = {
  ...darkGray,
  color: { ...darkGray.color, id: "silver", name: "Silver", hex: "#B8BABD" },
  rows: [{ key: "color.hex", spool: "#4A4A4A", catalog: "#B8BABD", spools: ["D4GKR"] }],
};

const catalog = {
  "GET /api/filament/catalog/filaments": { body: { total: 1, filaments: [sparkleCard], attribution: null } },
  "GET /api/filament/catalog/filaments/elegoo-pla-sparkle": { body: sparklePage },
};

async function searchFor(user: ReturnType<typeof userEvent.setup>, color: RegExp) {
  await user.click(await screen.findByRole("button", { name: "More ▾" }));
  await user.click(screen.getByRole("menuitem", { name: "Link to the catalog" }));
  const search = await screen.findByRole("dialog", {
    name: "Link spool D4GKR (ELEGOO PLA Sparkle Dark Gray) to the catalog",
  });
  await user.type(within(search).getByRole("combobox", { name: "Catalog filament" }), "sparkle");
  await user.click(await within(search).findByRole("option", { name: /ELEGOO PLA Sparkle/ }));
  const colors = await within(search).findByRole("radiogroup", { name: "Color" });
  await user.click(within(colors).getByRole("radio", { name: color }));
  await user.click(within(search).getByRole("button", { name: "Next" }));
  return search;
}

describe("linking keeps to the color the person is reviewing", () => {
  test("a suggestion that arrives late does not swap the color chosen in the search", async () => {
    const user = userEvent.setup();
    const suggestion = later<{ body: Suggestion | null }>();
    const api = openSpool(custom4, {
      ...catalog,
      "GET /api/filament/spools/D4GKR/link": ({ query }) => (query ? { body: darkGray } : suggestion.reply),
    });
    await searchFor(user, /Dark Gray/);
    const dialog = await screen.findByRole("dialog", {
      name: "Link spool D4GKR (ELEGOO PLA Sparkle Dark Gray) to the catalog",
    });
    await user.click(radio(dialog, "Bed", "60 °C"));

    suggestion.send({ body: silver });
    await screen.findByRole("region", { name: /Now in the catalog: .* Silver/ });
    expect(
      screen.queryByRole("dialog", { name: "Link spool D4GKR (ELEGOO PLA Sparkle Silver) to the catalog" }),
    ).toBeNull();
    expect(radio(dialog, "Bed", "60 °C").checked).toBe(true);
    await user.click(within(dialog).getByRole("button", { name: "Link" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(api.sent("POST", "/api/filament/spools/link")[0]?.body).toMatchObject({ color_id: darkGray.color.id });
  });

  test("a search cancelled while Next waits does not come back with its color", async () => {
    const user = userEvent.setup();
    const chosen = later<{ body: Suggestion }>();
    openSpool(custom4, {
      ...catalog,
      "GET /api/filament/spools/D4GKR/link": ({ query }) => (query ? chosen.reply : { body: null }),
    });
    const search = await searchFor(user, /Dark Gray/);
    await user.click(within(search).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    chosen.send({ body: darkGray });
    await user.click(screen.getByRole("button", { name: "More ▾" }));
    await user.click(screen.getByRole("menuitem", { name: "Link to the catalog" }));
    const again = await screen.findByRole("dialog", {
      name: "Link spool D4GKR (ELEGOO PLA Sparkle Dark Gray) to the catalog",
    });
    expect(within(again).getByRole("combobox", { name: "Catalog filament" })).toBeTruthy();
    expect(within(again).queryByRole("button", { name: "Link" })).toBeNull();
  });

  test("a color changed while Next waits drops the old color's reply", async () => {
    const user = userEvent.setup();
    const gray = later<{ body: Suggestion }>();
    openSpool(custom4, {
      ...catalog,
      "GET /api/filament/spools/D4GKR/link": ({ query }) =>
        query.includes(darkGray.color.id) ? gray.reply : { body: query ? silver : null },
    });
    const search = await searchFor(user, /Dark Gray/);
    await user.click(within(search).getByRole("radio", { name: /Silver/ }));

    gray.send({ body: darkGray });
    await waitFor(() =>
      expect((within(search).getByRole("button", { name: "Next" }) as HTMLButtonElement).disabled).toBe(false),
    );
    expect(screen.queryByRole("button", { name: "Link" })).toBeNull();
    await user.click(within(search).getByRole("button", { name: "Next" }));
    expect(
      await screen.findByRole("dialog", { name: "Link spool D4GKR (ELEGOO PLA Sparkle Silver) to the catalog" }),
    ).toBeTruthy();
  });

  test("a search that finds nothing offers no Start blank", async () => {
    const user = userEvent.setup();
    openSpool(custom4, {
      "GET /api/filament/spools/D4GKR/link": { body: null },
      "GET /api/filament/catalog/filaments": { body: { total: 0, filaments: [], attribution: null } },
    });
    await user.click(await screen.findByRole("button", { name: "More ▾" }));
    await user.click(screen.getByRole("menuitem", { name: "Link to the catalog" }));
    const search = await screen.findByRole("dialog", {
      name: "Link spool D4GKR (ELEGOO PLA Sparkle Dark Gray) to the catalog",
    });
    await user.type(within(search).getByRole("combobox", { name: "Catalog filament" }), "nothing");
    expect(await within(search).findByText(/No catalog filament matches/)).toBeTruthy();
    expect(within(search).queryByRole("button", { name: "Start blank" })).toBeNull();
  });
});
