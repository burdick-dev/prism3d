import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { OnePlace } from "../data/places";
import { CODES, places, RACK_C } from "./place-fixtures";
import { shelf } from "./spool-fixtures";

const rack: OnePlace = {
  place: {
    id: RACK_C,
    code: CODES[RACK_C],
    name: "Rack C",
    kind: "shelf",
    path: "Rack C",
    columns: 4,
    rows: 6,
    dehumidifier: false,
    last_dried: null,
  },
  shelf,
};

const print = () => screen.getByRole("link", { name: "Print place code" });

describe("Place codes", () => {
  test("a place's page shows its code, and Place code brings it up ready to print", async () => {
    window.history.replaceState(null, "", `/filament/places/${CODES[RACK_C]}`);
    fakeApi({ [`GET /api/filament/places/${CODES[RACK_C]}`]: { body: rack } });
    render(<FilamentApp />);
    await screen.findByRole("heading", { level: 1, name: "Rack C" });
    const user = userEvent.setup();

    const card = screen.getByRole("region", { name: "Place code" });
    const preview = within(card).getByRole("img", { name: "Place code for Rack C" });
    expect(preview.getAttribute("src")).toBe(`/api/filament/labels/places/${CODES[RACK_C]}.png`);
    expect(print().getAttribute("href")).toBe(`/api/filament/labels/places/${CODES[RACK_C]}.pdf`);
    expect(print().getAttribute("target")).toBe("_blank");
    expect(document.activeElement).not.toBe(print());

    await user.click(screen.getByRole("button", { name: "Place code" }));

    expect(document.activeElement).toBe(print());
  });

  test("a card's Code link on Places opens the place at its code", async () => {
    window.history.replaceState(null, "", "/filament/places");
    fakeApi({
      "GET /api/filament/places": { body: places },
      "GET /api/filament/reusable-spools": { body: { reusable_spools: [] } },
      [`GET /api/filament/places/${CODES[RACK_C]}`]: { body: rack },
    });
    render(<FilamentApp />);
    const code = await screen.findByRole("link", { name: "Code for Rack C" });
    const user = userEvent.setup();

    await user.click(code);

    await screen.findByRole("heading", { level: 1, name: "Rack C" });
    expect(window.location.pathname).toBe(`/filament/places/${CODES[RACK_C]}`);
    expect(window.location.hash).toBe("#place-code");
    expect(document.activeElement).toBe(print());
  });
});

describe("Place addresses", () => {
  test("an address from before place codes, with the place's id, still opens it, and its label uses the code", async () => {
    window.history.replaceState(null, "", `/filament/places/${RACK_C}`);
    fakeApi({ [`GET /api/filament/places/${RACK_C}`]: { body: rack } });
    render(<FilamentApp />);

    await screen.findByRole("heading", { level: 1, name: "Rack C" });
    expect(print().getAttribute("href")).toBe(`/api/filament/labels/places/${CODES[RACK_C]}.pdf`);
  });

  test("a code typed in small letters opens the place", async () => {
    window.history.replaceState(null, "", `/filament/places/${CODES[RACK_C].toLowerCase()}`);
    fakeApi({ [`GET /api/filament/places/${CODES[RACK_C]}`]: { body: rack } });
    render(<FilamentApp />);

    await screen.findByRole("heading", { level: 1, name: "Rack C" });
  });
});
