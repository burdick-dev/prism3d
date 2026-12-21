import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import { charcoalPage } from "./fixtures";
import { shelf, spool12 } from "./spool-fixtures";

const LABELS = "/api/filament/labels";

const href = (card: HTMLElement, name: string) => within(card).getByRole("link", { name }).getAttribute("href");

const choices = (card: HTMLElement) =>
  within(card)
    .getAllByRole("combobox")
    .map((select) => `${select.closest("label")?.firstChild?.textContent}: ${(select as HTMLSelectElement).value}`);

describe("labels", () => {
  test("a spool's library label shows its preview and opens or saves the label with the chosen slots", async () => {
    const user = userEvent.setup();
    window.history.replaceState(null, "", "/filament/spools/K7Q2M");
    fakeApi({ "GET /api/filament/spools/K7Q2M": { body: spool12 } });
    render(<FilamentApp />);

    const card = await screen.findByRole("region", { name: "Library label" });
    expect(choices(card)).toEqual([
      "File type: png",
      "RGB: hex",
      "Slot 1: nozzle",
      "Slot 2: bed",
      "Slot 3: dry",
      "Slot 4: chamber",
    ]);
    const preview = within(card).getByRole("img", { name: "Library label preview" });
    expect(preview.getAttribute("src")).toBe(
      `${LABELS}/spools/K7Q2M.png?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=chamber&v=2`,
    );

    await user.selectOptions(within(card).getByRole("combobox", { name: "File type" }), "PDF");
    await user.selectOptions(within(card).getByRole("combobox", { name: "RGB" }), "No RGB");
    const slot4 = within(card).getByRole("combobox", { name: "Slot 4" });
    expect(within(slot4).getByRole("option", { name: "Home" })).toBeTruthy();
    expect(within(slot4).queryByRole("option", { name: "Net" })).toBeNull();
    await user.selectOptions(slot4, "Max flow");

    expect(href(card, "View")).toBe(
      `${LABELS}/spools/K7Q2M.pdf?rgb=none&slot1=nozzle&slot2=bed&slot3=dry&slot4=max_flow`,
    );
    expect(within(card).getByRole("link", { name: "View" }).getAttribute("target")).toBe("_blank");
    expect(href(card, "Download")).toBe(
      `${LABELS}/spools/K7Q2M.pdf?rgb=none&slot1=nozzle&slot2=bed&slot3=dry&slot4=max_flow&download=`,
    );
    // The preview is always the PNG the printer gets.
    expect(preview.getAttribute("src")).toBe(
      `${LABELS}/spools/K7Q2M.png?rgb=none&slot1=nozzle&slot2=bed&slot3=dry&slot4=max_flow&v=2`,
    );
    expect(within(card).getByText(/The QR code opens this spool\./)).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Print label" }));
    expect(document.activeElement).toBe(within(card).getByRole("combobox", { name: "File type" }));
  });

  test("weighing a spool draws its label's preview again, keeping the chosen slots", async () => {
    const user = userEvent.setup();
    const weighed = {
      ...spool12,
      remaining_grams: 600,
      history: [
        ...spool12.history,
        { kind: "weighed" as const, detail: { from: 640, to: 600 }, at: "2026-12-11T10:00:00Z" },
      ],
    };
    window.history.replaceState(null, "", "/filament/spools/K7Q2M");
    fakeApi({
      "GET /api/filament/spools/K7Q2M": { body: spool12 },
      "POST /api/filament/spools/K7Q2M/weight": { body: weighed },
    });
    render(<FilamentApp />);

    const card = await screen.findByRole("region", { name: "Library label" });
    await user.selectOptions(within(card).getByRole("combobox", { name: "Slot 1" }), "TD");
    await user.type(screen.getByLabelText("Scale reading, with the spool"), "745");
    await user.click(within(screen.getByRole("form", { name: "Update weight" })).getByRole("button", { name: "Save" }));

    await waitFor(() =>
      expect(within(card).getByRole("img", { name: "Library label preview" }).getAttribute("src")).toBe(
        `${LABELS}/spools/K7Q2M.png?rgb=hex&slot1=td&slot2=bed&slot3=dry&slot4=chamber&v=3`,
      ),
    );
  });
});

describe("catalog labels and QR links", () => {
  test("a color's catalog label prints its catalog values and offers no home", async () => {
    const user = userEvent.setup();
    window.history.replaceState(null, "", "/filament/catalog/colors/polyterra-black");
    fakeApi({
      "GET /api/filament/catalog/colors/polyterra-black": { body: charcoalPage },
      "GET /api/filament/spools": { body: shelf },
    });
    render(<FilamentApp />);

    const card = await screen.findByRole("region", { name: "Catalog label" });
    expect(choices(card).slice(2)).toEqual(["Slot 1: nozzle", "Slot 2: bed", "Slot 3: dry", "Slot 4: td"]);
    const slot = within(card).getByRole("combobox", { name: "Slot 4" });
    expect(within(slot).queryByRole("option", { name: "Home" })).toBeNull();
    expect(within(slot).queryByRole("option", { name: "Net" })).toBeNull();
    expect(href(card, "View")).toBe(
      `${LABELS}/colors/polyterra-black.png?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=td`,
    );
    expect(within(card).getByText(/The QR code opens this color\./)).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Print label" }));
    expect(document.activeElement).toBe(within(card).getByRole("combobox", { name: "File type" }));
  });

  test("a library label's QR link opens its spool's page", async () => {
    window.history.replaceState(null, "", "/filament/s/K7Q2M");
    fakeApi({ "GET /api/filament/spools/K7Q2M": { body: spool12 } });
    render(<FilamentApp />);

    expect(await screen.findByRole("heading", { level: 1, name: "Aqua Blue" })).toBeTruthy();
    await waitFor(() => expect(window.location.pathname).toBe("/filament/spools/K7Q2M"));
  });

  test("a QR link's code typed in lower case opens the same spool", async () => {
    window.history.replaceState(null, "", "/filament/s/k7q2m");
    fakeApi({ "GET /api/filament/spools/K7Q2M": { body: spool12 } });
    render(<FilamentApp />);

    expect(await screen.findByRole("heading", { level: 1, name: "Aqua Blue" })).toBeTruthy();
    await waitFor(() => expect(window.location.pathname).toBe("/filament/spools/K7Q2M"));
  });
});
