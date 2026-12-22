import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { FilamentApp } from "../app";
import type { Spool } from "../data/spools";
import { custom4, values4, values12 } from "./custom-fixtures";
import { polyterra } from "./fixtures";
import { spool12 } from "./spool-fixtures";

function open(spool: Spool, routes: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", `/filament/spools/${spool.code}`);
  const api = fakeApi({
    "GET /api/filament/spools/K7Q2M": { body: spool12 },
    "GET /api/filament/spools/K7Q2M/details": { body: values12 },
    "GET /api/filament/spools/D4GKR": { body: custom4 },
    "GET /api/filament/spools/D4GKR/details": { body: values4 },
    "GET /api/filament/catalog/filaments/polymaker-polyterra-pla": { body: polyterra },
    ...routes,
  });
  render(<FilamentApp />);
  return api;
}

async function more(user: ReturnType<typeof userEvent.setup>, item: string) {
  await user.click(await screen.findByRole("button", { name: "More ▾" }));
  await user.click(screen.getByRole("menuitem", { name: item }));
}

describe("a spool's own values", () => {
  test("a custom spool says so, links to no catalog page, and opens Edit filament from its header", async () => {
    const user = userEvent.setup();
    const api = open(custom4);

    expect(await screen.findByRole("heading", { level: 1, name: "Dark Gray" })).toBeTruthy();
    const paragraphs = screen.getAllByRole("paragraph").map((paragraph) => paragraph.textContent);
    expect(nth(paragraphs, 1)).toBe("Custom spool · ELEGOO PLA Sparkle · PLA · 1.75 mm · #4A4A4A · TD 3.2");
    expect(screen.queryByRole("link", { name: /PLA Sparkle/ })).toBeNull();
    const datasheet = screen.getByRole("region", { name: "Datasheet" });
    expect(within(datasheet).getByText("55 MPa")).toBeTruthy();
    expect(within(datasheet).queryByRole("link", { name: "Data sheet" })).toBeNull();
    expect(api.sent("GET", "/api/filament/catalog/filaments/")).toEqual([]);

    await user.click(screen.getByRole("button", { name: "Edit filament" }));
    const dialog = await screen.findByRole("dialog", { name: "Edit filament · Dark Gray" });
    expect(within(dialog).getByText("ELEGOO PLA Sparkle · PLA · 1.75 mm · custom spool")).toBeTruthy();
    expect(((await within(dialog).findByRole("textbox", { name: "Brand" })) as HTMLInputElement).value).toBe("ELEGOO");
    expect(within(dialog).queryByText(/The others follow the catalog/)).toBeNull();
  });
});

describe("a custom spool's own values", () => {
  test("a custom spool's Edit filament has no catalog to compare with (Figma 309:2992)", async () => {
    const user = userEvent.setup();
    const datasheet = values4.values.filament.datasheet.slice(0, 3);
    const edited = {
      ...values4,
      values: { ...values4.values, filament: { ...values4.values.filament, datasheet } },
      yours: ["brand", "filament.bed"],
    };
    open(custom4, { "GET /api/filament/spools/D4GKR/details": { body: edited } });

    await user.click(await screen.findByRole("button", { name: "Edit filament" }));
    const dialog = await screen.findByRole("dialog", { name: "Edit filament · Dark Gray" });
    expect(within(dialog).getByText("ELEGOO PLA Sparkle · PLA · 1.75 mm · custom spool")).toBeTruthy();
    expect(await within(dialog).findByRole("textbox", { name: "Brand" })).toBeTruthy();
    expect(within(dialog).queryByText(/Yours · catalog/)).toBeNull();
    expect(within(dialog).queryByRole("button", { name: "Use the catalog’s" })).toBeNull();
    expect(
      within(dialog).getByText("These values are this spool’s own. Print settings are changed on the spool page."),
    ).toBeTruthy();
    expect(within(dialog).getByRole("button", { name: "Show all 3 ▸" })).toBeTruthy();
  });

  test("Edit filament shows a value of the spool's own beside the catalog's, and puts it back", async () => {
    const user = userEvent.setup();
    const api = open(spool12, {
      "PATCH /api/filament/spools/K7Q2M/details": {
        body: { ...spool12, history: [...spool12.history, spool12.history[0]] },
      },
    });
    await more(user, "Edit filament");

    const dialog = await screen.findByRole("dialog", { name: "Edit filament · Aqua Blue" });
    expect(within(dialog).getByText("Polymaker PolyTerra PLA · PLA · 1.75 mm · linked to the catalog")).toBeTruthy();
    const bed = (await within(dialog).findByRole("textbox", { name: "Bed" })) as HTMLInputElement;
    expect(bed.value).toBe("50–60 °C");
    expect(within(dialog).getByText(/Yours · catalog 25–60 °C/)).toBeTruthy();
    expect((within(dialog).getByRole("textbox", { name: "Nozzle" }) as HTMLInputElement).value).toBe("190–230 °C");
    expect((within(dialog).getByRole("textbox", { name: "Drying" }) as HTMLInputElement).value).toBe("55 °C · 6 h");
    const color = within(dialog).getByRole("group", { name: "Color" });
    expect((within(color).getByRole("textbox", { name: "Color name" }) as HTMLInputElement).value).toBe("Aqua Blue");
    expect(within(dialog).getByRole("textbox", { name: "Tensile strength, X-Y" })).toBeTruthy();
    expect(within(dialog).queryByRole("textbox", { name: "Vicat softening" })).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Show all 5 ▸" }));
    expect(within(dialog).getByRole("textbox", { name: "Vicat softening" })).toBeTruthy();

    await user.click(within(dialog).getByRole("button", { name: "Use the catalog’s" }));
    expect(bed.value).toBe("25–60 °C");
    const nozzle = within(dialog).getByRole("textbox", { name: "Nozzle" });
    await user.clear(nozzle);
    await user.type(nozzle, "200-220");
    await user.click(within(dialog).getByRole("button", { name: "Save" }));

    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(api.sent("PATCH", "/api/filament/spools/K7Q2M/details")[0]?.body).toEqual({
      "filament.nozzle": { min: 200, max: 220 },
      "filament.bed": null,
    });
  });
});

describe("Edit filament refusals and the More menu", () => {
  test("Edit filament shows the service's refusal and what cannot be read", async () => {
    const user = userEvent.setup();
    const api = open(spool12, {
      "PATCH /api/filament/spools/K7Q2M/details": { status: 422, body: { error: "A spool needs a brand." } },
    });
    await more(user, "Edit filament");
    const dialog = await screen.findByRole("dialog", { name: "Edit filament · Aqua Blue" });
    const hex = await within(dialog).findByRole("textbox", { name: "Hex" });
    await user.clear(hex);
    await user.type(hex, "gray");
    await user.click(within(dialog).getByRole("button", { name: "Save" }));
    expect(within(dialog).getByText("Hex: type six digits, such as #4A4A4A.")).toBeTruthy();
    expect(api.sent("PATCH", "/api/filament/spools/K7Q2M/details")).toEqual([]);

    await user.clear(hex);
    await user.type(hex, "8a3b2b");
    await user.click(within(dialog).getByRole("button", { name: "Save" }));
    expect(await within(dialog).findByText("A spool needs a brand.")).toBeTruthy();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  test("Edit filament says when the spool has no values to edit", async () => {
    const user = userEvent.setup();
    open(spool12, {
      "GET /api/filament/spools/K7Q2M/details": { status: 409, body: { error: "No values of its own yet." } },
    });
    await more(user, "Edit filament");
    expect(await screen.findByText("No values of its own yet.")).toBeTruthy();
  });

  test("the More menu opens Edit, closes on Escape, and starts another like this one", async () => {
    const user = userEvent.setup();
    open(spool12);
    await more(user, "Edit purchase");
    expect(await screen.findByRole("dialog", { name: "Edit purchase · Aqua Blue" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Cancel" }));

    await user.click(screen.getByRole("button", { name: "More ▾" }));
    expect(screen.getByRole("menu")).toBeTruthy();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();

    await more(user, "Add another like this");
    expect(window.location.pathname + window.location.search).toBe("/filament/spools/new?like=K7Q2M");
  });
});
