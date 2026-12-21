import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import { oceanPage, routes } from "./on-order-fixtures";
import { spool12 } from "./spool-fixtures";

function open(path: string, more: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", path);
  const api = fakeApi({ ...routes, ...more });
  render(<FilamentApp />);
  return api;
}

const list = () => screen.getByRole("region", { name: "On order" });

describe("On order in My spools", () => {
  test("the chip lists the spools awaiting delivery, each to open or receive (Figma 729:277)", async () => {
    const user = userEvent.setup();
    open("/filament/spools");

    await user.click(await screen.findByRole("button", { name: "On order · 3" }));

    expect(window.location.search).toBe("?ordered=true");
    expect(within(list()).getByText("Awaiting delivery").textContent).toBe("Awaiting delivery 3");
    const names = within(list())
      .getAllByRole("listitem")
      .map((row) => row.querySelector(".spool-name")?.textContent);
    expect(names).toEqual([
      "PLA Basic · Jade WhiteJ4DWT · BL-10482 · Bambu Lab · Awaiting delivery",
      "Ocean BlueP7Q3K · BL-10482 · Bambu Lab · Awaiting delivery",
      "PLA Basic · Jade WhiteZ8RTM · Awaiting delivery",
    ]);
    expect(within(list()).getByRole("link", { name: "Ocean Blue" }).getAttribute("href")).toBe(
      "/filament/spools/P7Q3K",
    );
    expect(within(list()).getByRole("link", { name: "Receive P7Q3K" }).getAttribute("href")).toBe(
      "/filament/receive?spools=P7Q3K",
    );
    // The spools in stock are not listed with them, and no other choice is in use.
    expect(screen.queryByText(/K7Q2M/)).toBeNull();
    expect(screen.getByRole("button", { name: "On order · 3" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: /^Spools · / }).getAttribute("aria-pressed")).toBe("false");
    expect(screen.getByRole("button", { name: /^Spools \d/ }).getAttribute("aria-pressed")).toBe("false");
  });

  test("an address with other filters too shows only On order in use", async () => {
    open("/filament/spools?ordered=true&in=printers&low=true");

    await screen.findByRole("region", { name: "On order" });
    for (const chip of ["In printers", "Running low"]) {
      expect(screen.getByRole("button", { name: new RegExp(`^${chip} · `) }).getAttribute("aria-pressed")).toBe(
        "false",
      );
    }
  });

  test("Select spools to receive receives the ones chosen together; Cancel goes back", async () => {
    const user = userEvent.setup();
    open("/filament/spools?ordered=true");

    await user.click(
      await within(await screen.findByRole("region", { name: "On order" })).findByRole("button", {
        name: "Select spools to receive",
      }),
    );
    expect(within(list()).getByText("Select the spools that arrived.")).toBeTruthy();
    expect(within(list()).queryByRole("link", { name: /^Receive / })).toBeNull();
    await user.click(within(list()).getByRole("checkbox", { name: "Select P7Q3K, Ocean Blue" }));
    await user.click(within(list()).getByRole("checkbox", { name: "Select J4DWT, PLA Basic · Jade White" }));
    await user.click(within(list()).getByRole("checkbox", { name: "Select P7Q3K, Ocean Blue" }));
    await user.click(within(list()).getByRole("checkbox", { name: "Select Z8RTM, PLA Basic · Jade White" }));
    expect(within(list()).getByRole("link", { name: "Receive 2 spools" }).getAttribute("href")).toBe(
      "/filament/receive?spools=J4DWT,Z8RTM",
    );

    await user.click(within(list()).getByRole("button", { name: "Cancel" }));
    expect(within(list()).queryByRole("checkbox")).toBeNull();
    expect(within(list()).getByRole("button", { name: "Select spools to receive" })).toBeTruthy();
  });

  test("the search finds a spool by what it was sold as, and says when none matches", async () => {
    const user = userEvent.setup();
    open("/filament/spools?ordered=true&q=ocean");

    await screen.findByRole("region", { name: "On order" });
    expect(within(list()).getAllByRole("listitem")).toHaveLength(1);
    expect(screen.getByRole("button", { name: "On order · 1" })).toBeTruthy();
    // One spool leaves nothing to select together.
    expect(within(list()).queryByRole("button", { name: "Select spools to receive" })).toBeNull();
    await user.clear(screen.getByRole("searchbox", { name: "Find a spool" }));
    await user.type(screen.getByRole("searchbox", { name: "Find a spool" }), "nothing like it");
    expect(within(list()).getByText("No spool matches. Try another search.")).toBeTruthy();
  });

  test("a search that leaves one spool keeps the selection's Receive and Cancel", async () => {
    const user = userEvent.setup();
    open("/filament/spools?ordered=true");

    await user.click(await screen.findByRole("button", { name: "Select spools to receive" }));
    await user.click(within(list()).getByRole("checkbox", { name: "Select P7Q3K, Ocean Blue" }));
    await user.type(screen.getByRole("searchbox", { name: "Find a spool" }), "ocean");

    expect(within(list()).getAllByRole("listitem")).toHaveLength(1);
    expect(within(list()).getByRole("link", { name: "Receive 1 spool" })).toBeTruthy();
    await user.click(within(list()).getByRole("button", { name: "Cancel" }));
    expect(within(list()).queryByRole("checkbox")).toBeNull();
  });

  test("with nothing on order, it says so", async () => {
    open("/filament/spools?ordered=true", { "GET /api/filament/spools/on-order": { body: { spools: [] } } });

    expect(await screen.findByText("No spool is on order.")).toBeTruthy();
  });

  test("a list that cannot be read says so", async () => {
    open("/filament/spools?ordered=true", { "GET /api/filament/spools/on-order": { status: 500 } });

    expect(await screen.findByText(/could not be read/)).toBeTruthy();
  });
});

describe("a spool on order's page", () => {
  test("offers Receive, and nothing that needs the spool in hand (Figma 729:279)", async () => {
    open("/filament/spools/P7Q3K", { "GET /api/filament/spools/P7Q3K": { body: oceanPage } });

    expect(await screen.findByRole("heading", { level: 1, name: "Ocean Blue" })).toBeTruthy();
    expect(screen.getByText("On order", { selector: ".status-pill" })).toBeTruthy();
    const banner = screen.getByRole("region", { name: "On order" });
    expect(within(banner).getByText("On order · 1 kg · No place assigned")).toBeTruthy();
    expect(within(banner).getByText("Unavailable for AMS matching, usage and drying until received.")).toBeTruthy();
    expect(within(banner).getByRole("link", { name: "Back to on order" }).getAttribute("href")).toBe(
      "/filament/spools?ordered=true",
    );
    for (const link of screen.getAllByRole("link", { name: "Receive" })) {
      expect(link.getAttribute("href")).toBe("/filament/receive?spools=P7Q3K");
    }
    for (const gone of ["Move", "Update weight", "Print label"]) {
      expect(screen.queryByRole("button", { name: gone })).toBeNull();
    }
    expect(screen.queryByRole("region", { name: "Where it is" })).toBeNull();
    expect(screen.queryByRole("region", { name: "Tags" })).toBeNull();
    expect(screen.queryByRole("region", { name: "Weight" })).toBeNull();
    expect(screen.getByRole("region", { name: "Purchase details" })).toBeTruthy();
  });

  test("a spool in stock has no On order banner", async () => {
    open("/filament/spools/K7Q2M", { "GET /api/filament/spools/K7Q2M": { body: spool12 } });

    expect(await screen.findByRole("region", { name: "Where it is" })).toBeTruthy();
    expect(screen.getByRole("region", { name: "Weight" })).toBeTruthy();
    expect(screen.queryByRole("region", { name: "On order" })).toBeNull();
  });
});
