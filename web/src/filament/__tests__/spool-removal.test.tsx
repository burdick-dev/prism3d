import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { Spool } from "../data/spools";
import { listed, spool12 } from "./spool-fixtures";

const PATH = "/api/filament/spools/K7Q2M";
const usedUp: Spool = { ...spool12, remaining_grams: 0, archived_at: "2026-12-10T12:00:00Z", archive_reason: null };
const removed: Spool = { ...usedUp, removed_at: "2026-12-17T09:00:00Z" };

async function open(spool: Spool, routes: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", "/filament/spools/K7Q2M");
  const api = fakeApi({ [`GET ${PATH}`]: { body: spool }, ...routes });
  render(<FilamentApp />);
  await screen.findByRole("heading", { level: 1, name: "Aqua Blue" });
  return { api, user: userEvent.setup() };
}

describe("removing a used-up spool", () => {
  test("Remove takes it out of the lists and its page offers Restore", async () => {
    const { api, user } = await open(usedUp, {
      [`POST ${PATH}/removed`]: { body: removed },
      [`DELETE ${PATH}/removed`]: { body: usedUp },
    });

    expect(screen.getByRole("button", { name: /^More/ })).toBeTruthy();
    await user.click(within(screen.getByRole("region", { name: "Used up" })).getByRole("button", { name: "Remove" }));
    expect(api.sent("POST", `${PATH}/removed`)).toHaveLength(1);
    const banner = screen.getByRole("region", { name: "Removed" });
    expect(within(banner).getByText("Removed on Dec 17, 2026 · used up on Dec 10, 2026")).toBeTruthy();
    expect(screen.getByText("Removed", { selector: ".status-pill" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Not used up after all" })).toBeNull();
    expect(screen.queryByRole("button", { name: /^More/ })).toBeNull();

    await user.click(within(banner).getByRole("button", { name: "Restore" }));
    expect(api.sent("DELETE", `${PATH}/removed`)).toHaveLength(1);
    expect(screen.getByRole("button", { name: "Not used up after all" })).toBeTruthy();
  });

  test("a refusal is shown in the banner", async () => {
    const { user } = await open(usedUp, {
      [`POST ${PATH}/removed`]: { status: 409, body: { error: "This spool is removed already." } },
    });
    await user.click(screen.getByRole("button", { name: "Remove" }));
    expect(screen.getByRole("alert").textContent).toBe("This spool is removed already.");
  });
});

describe("deleting a spool that was used", () => {
  const shelf = {
    attribution: null,
    counts: { spools: 2, in_printers: 0, drying: 0, running_low: 0, used_up: 0, on_order: 0 },
    groups: [
      {
        filament: null,
        spools: [listed("K7Q2M", "Aqua Blue"), { ...listed("R4T9X", "Orange"), remaining_grams: 860 }],
      },
    ],
  };

  async function openDelete(routes: Parameters<typeof fakeApi>[0] = {}) {
    const opened = await open(spool12, {
      [`GET ${PATH}/deleting`]: { body: { prints: 3, grams: 140, drying_runs: 1, tags: 1 } },
      "GET /api/filament/spools": { body: shelf },
      "GET /api/filament/spools/used-up": { body: { spools: [] } },
      ...routes,
    });
    await opened.user.click(
      within(screen.getByRole("region", { name: "Purchase details" })).getByRole("button", { name: "Edit" }),
    );
    const edit = screen.getByRole("dialog");
    await opened.user.click(within(edit).getByText("Finished with it"));
    await opened.user.click(within(edit).getByRole("button", { name: "Delete…" }));
    const dialog = await screen.findByRole("dialog", {
      name: "Delete spool K7Q2M (Polymaker PolyTerra PLA Aqua Blue)",
    });
    return { ...opened, dialog };
  }

  test("its prints and drying move to a replacement, which loses their grams unless asked not to", async () => {
    const { api, user, dialog } = await openDelete({ [`DELETE ${PATH}`]: { status: 204 } });

    expect(within(dialog).getByText("3 prints, 140 g")).toBeTruthy();
    await user.click(within(dialog).getByRole("button", { name: "Delete and move" }));
    expect(within(dialog).getByRole("alert").textContent).toBe("Choose the spool its prints and drying runs move to.");
    expect(api.sent("DELETE", PATH)).toEqual([]);

    const picker = within(dialog).getByLabelText("Move them to");
    expect(within(picker).queryByRole("option", { name: /K7Q2M/ })).toBeNull();
    await user.selectOptions(picker, "R4T9X");
    expect(within(dialog).getByText(/R4T9X would have 720 g left\./)).toBeTruthy();
    await user.click(within(dialog).getByLabelText("Take the 140 g off R4T9X too"));
    expect(within(dialog).getByText(/R4T9X keeps 860 g\./)).toBeTruthy();
    await user.click(within(dialog).getByRole("button", { name: "Delete and move" }));

    expect(api.sent("DELETE", PATH)[0]?.query).toBe("?replacement=R4T9X&take_usage=false");
    expect(window.location.pathname).toBe("/filament/spools");
  });

  test("a refusal from the service is shown in the dialog", async () => {
    const { user, dialog } = await openDelete({
      [`DELETE ${PATH}`]: { status: 422, body: { error: "The replacement is removed. Choose a spool that is not." } },
    });
    await user.selectOptions(within(dialog).getByLabelText("Move them to"), "R4T9X");
    await user.click(within(dialog).getByRole("button", { name: "Delete and move" }));
    expect(within(dialog).getByRole("alert").textContent).toBe(
      "The replacement is removed. Choose a spool that is not.",
    );
  });
});
