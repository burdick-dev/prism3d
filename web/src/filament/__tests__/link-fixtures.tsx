import { render, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { Card, FilamentPage } from "../data/catalog";
import type { Suggestion } from "../data/linking";
import type { Spool } from "../data/spools";
import { custom4 } from "./custom-fixtures";
import { polyterra } from "./fixtures";
import { spool12 } from "./spool-fixtures";

const filament = { id: "elegoo-pla-sparkle", brand: "ELEGOO", name: "PLA Sparkle", material: "PLA" };

/** ELEGOO PLA Sparkle in Dark Gray, now in the catalog, for custom spool D4GKR. */
export const darkGray: Suggestion = {
  color: {
    id: "5d1c0000-0000-4000-8000-000000000001",
    name: "Dark Gray",
    hex: "#555759",
    hexes: [],
    transmission_distance: 2.9,
  },
  filament: { ...filament, diameters: [1.75], drying: null },
  spools: ["D4GKR"],
  rows: [
    { key: "color.hex", spool: "#4A4A4A", catalog: "#555759", spools: ["D4GKR"] },
    { key: "filament.bed", spool: { min: 60, max: 60 }, catalog: { min: 50, max: 60 }, spools: ["D4GKR"] },
    { key: "color.transmission_distance", spool: 3.2, catalog: 2.9, spools: ["D4GKR"] },
    { key: "size.empty_spool_weight", spool: 165, catalog: 160, spools: ["D4GKR"] },
  ],
};

/** ELEGOO PLA Sparkle as the catalog search and its page answer, with Dark Gray among its colors. */
export const sparkleCard = { ...filament, id: "elegoo-pla-sparkle", colors: [], owned: 0 } as unknown as Card;
export const sparklePage = {
  attribution: null,
  owned: {},
  filament: {
    ...polyterra.filament,
    id: "elegoo-pla-sparkle",
    name: "PLA Sparkle",
    brand: { id: "elegoo", name: "ELEGOO" },
    colors: [
      { ...polyterra.filament.colors[0], id: darkGray.color.id, name: "Dark Gray", hex: "#555759", hexes: [] },
      { ...polyterra.filament.colors[0], id: "silver", name: "Silver", hex: "#B8BABD", hexes: [] },
    ],
  },
} as FilamentPage;

export const linked = (spool: Spool): Spool => ({
  ...spool,
  custom: false,
  history: [...spool.history, { kind: "linked", detail: {}, at: "2026-12-13T10:00:00Z" }],
});

export function openSpool(spool: Spool, routes: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", `/filament/spools/${spool.code}`);
  const api = fakeApi({
    "GET /api/filament/spools/D4GKR": { body: custom4 },
    "GET /api/filament/spools/D4GKR/link": { body: darkGray },
    "GET /api/filament/spools/K7Q2M": { body: spool12 },
    "POST /api/filament/spools/link": { body: { spools: [linked(custom4)] } },
    ...routes,
  });
  render(<FilamentApp />);
  return api;
}

export const radio = (dialog: HTMLElement, value: string, text: string) =>
  within(within(dialog).getByRole("radiogroup", { name: value })).getByRole("radio", {
    name: text,
  }) as HTMLInputElement;
