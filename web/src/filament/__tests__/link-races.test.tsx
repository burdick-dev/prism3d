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

/** The same filament in Silver, another colour the catalog could suggest for #4. */
const silver: Suggestion = {
  ...darkGray,
  color: { ...darkGray.color, id: "silver", name: "Silver", hex: "#B8BABD" },
  rows: [{ key: "color.hex", spool: "#4A4A4A", catalog: "#B8BABD", spools: [4] }],
};

const catalog = {
  "GET /api/filament/catalog/filaments": { body: { total: 1, filaments: [sparkleCard], attribution: null } },
  "GET /api/filament/catalog/filaments/elegoo-pla-sparkle": { body: sparklePage },
};

async function searchForDarkGray(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole("button", { name: "More ▾" }));
  await user.click(screen.getByRole("menuitem", { name: "Link to the catalog" }));
  const search = await screen.findByRole("dialog", { name: "Link #4 Dark Gray to the catalog" });
  await user.type(within(search).getByRole("combobox", { name: "Catalog filament" }), "sparkle");
  await user.click(await within(search).findByRole("option", { name: /ELEGOO PLA Sparkle/ }));
  const colours = await within(search).findByRole("radiogroup", { name: "Colour" });
  await user.click(within(colours).getByRole("radio", { name: /Dark Gray/ }));
  await user.click(within(search).getByRole("button", { name: "Next" }));
  return search;
}

describe("linking keeps to the colour the person is reviewing", () => {
  test("a suggestion that arrives late does not swap the colour chosen in the search", async () => {
    const user = userEvent.setup();
    const suggestion = later<{ body: Suggestion | null }>();
    const api = openSpool(custom4, {
      ...catalog,
      "GET /api/filament/spools/4/link": ({ query }) => (query ? { body: darkGray } : suggestion.reply),
    });
    await searchForDarkGray(user);
    const dialog = await screen.findByRole("dialog", { name: "Link #4 Dark Gray to the catalog" });
    await user.click(radio(dialog, "Bed", "60 °C"));

    suggestion.send({ body: silver });
    await screen.findByRole("region", { name: /Now in the catalog: .* Silver/ });
    expect(screen.queryByRole("dialog", { name: "Link #4 Silver to the catalog" })).toBeNull();
    expect(radio(dialog, "Bed", "60 °C").checked).toBe(true);
    await user.click(within(dialog).getByRole("button", { name: "Link" }));
    await waitFor(() => expect(api.sent("POST", "/api/filament/spools/link")).toHaveLength(1));
    expect(api.sent("POST", "/api/filament/spools/link")[0]?.body).toMatchObject({ color_id: darkGray.color.id });
  });

  test("a search cancelled while Next waits does not come back with its colour", async () => {
    const user = userEvent.setup();
    const chosen = later<{ body: Suggestion }>();
    openSpool(custom4, {
      ...catalog,
      "GET /api/filament/spools/4/link": ({ query }) => (query ? chosen.reply : { body: null }),
    });
    const search = await searchForDarkGray(user);
    await user.click(within(search).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    chosen.send({ body: darkGray });
    await user.click(screen.getByRole("button", { name: "More ▾" }));
    await user.click(screen.getByRole("menuitem", { name: "Link to the catalog" }));
    const again = await screen.findByRole("dialog", { name: "Link #4 Dark Gray to the catalog" });
    expect(within(again).getByRole("combobox", { name: "Catalog filament" })).toBeTruthy();
    expect(within(again).queryByRole("button", { name: "Link" })).toBeNull();
  });
});
