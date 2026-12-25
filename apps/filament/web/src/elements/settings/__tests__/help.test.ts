import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen } from "@testing-library/dom";
import { addresses, card, clients, heading, member, mount, reset, status } from "./fixture";

afterEach(reset);

function openCardHelp(shown: HTMLElement, name: string) {
  let entry: unknown;
  shown.addEventListener(
    "learn-more",
    (event) => {
      if (event instanceof CustomEvent) entry = event.detail;
    },
    { once: true },
  );
  const region = screen.getByRole("region", { name });
  fireEvent.click(card(name).getByRole("button", { name: "Learn more" }));
  return { bookmark: region.id, entry };
}

test("Admin card help is available when registration is closed or the Spoolman list cannot load", async () => {
  const { shown, sent } = mount(
    { standaloneFilament: true, policy: "open" },
    { [`GET ${addresses}`]: () => status(503) },
  );
  await screen.findByRole("alert");
  expect(openCardHelp(shown, "Filament API clients")).toEqual({
    bookmark: "api-clients",
    entry: "filament.api-clients",
  });
  expect(openCardHelp(shown, "Spoolman-compatible API")).toEqual({
    bookmark: "spoolman-access",
    entry: "filament.spoolman-access",
  });
  expect(sent.some(({ url }) => url === clients)).toBe(false);
  expect(sent.filter(({ method }) => method !== "GET")).toEqual([]);
});

test.each([false, true])(
  "Member invoice help uses one bookmark in either release (standalone: %s)",
  async (standaloneFilament) => {
    const { shown, navigations } = mount({ session: member, invoiceAi: true, standaloneFilament });
    await heading("No provider you can use");
    expect(openCardHelp(shown, "Invoice reading")).toEqual({
      bookmark: "invoice-reading",
      entry: "filament.invoice-reading",
    });
    expect(navigations).toEqual([]);
    expect(screen.queryByRole("region", { name: "Filament API clients" })).toBeNull();
    expect(screen.queryByRole("region", { name: "Spoolman-compatible API" })).toBeNull();
  },
);
