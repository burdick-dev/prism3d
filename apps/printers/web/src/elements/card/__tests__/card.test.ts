import { afterEach, expect, test } from "bun:test";
import { installRuntime } from "@prism3d/shared/runtime";
import { screen, within } from "@testing-library/dom";
import { element } from "../card";

customElements.define("printers-card", element);
afterEach(() => document.body.replaceChildren());

test("a card exposes the printer and keeps its readings accessible in light DOM", async () => {
  const card = new element();
  card.setAttribute("printer-name", "Bench One");
  card.setAttribute("model-name", "Snapmaker U1");
  card.setAttribute("state", "printing");
  document.body.append(card);
  const readings = document.createElement("section");
  readings.setAttribute("aria-label", "Readings");
  card.setCardParts({
    machine: document.createElement("span"),
    tools: document.createElement("div"),
    summary: document.createElement("div"),
    details: readings,
    actions: document.createElement("div"),
  });
  const shown = within(await screen.findByRole("article", { name: "Bench One" }));
  expect(shown.getByRole("heading", { name: "Bench One" })).toBe(shown.getByRole("heading", { level: 2 }));
  expect(shown.getByRole("region", { name: "Readings" })).toBe(readings);
  expect(card.shadowRoot).toBeNull();
  card.setAttribute("printer-name", "Bench Two");
  expect(await shown.findByRole("heading", { name: "Bench Two" })).toBe(screen.getByRole("heading"));
});

test("the card delegates spool placement to the installed Filament publication", async () => {
  const host = document.implementation.createHTMLDocument();
  const placed = host.createElement("div");
  installRuntime(host, {
    installed: [{ id: "filament", apiBase: "/api/filament/" }],
    placeElement: async (owner, tag) => {
      expect([owner, tag]).toEqual(["filament", "filament-spool"]);
      return placed;
    },
  });
  const card = new element();
  host.adoptNode(card);
  expect(await card.placeSpool()).toBe(placed);
});
