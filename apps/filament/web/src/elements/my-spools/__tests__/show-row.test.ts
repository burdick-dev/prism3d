import { expect, test } from "bun:test";
import { open, screen, waitFor, within } from "../../../__tests__/fixture";
import { archived, ordered, place, shelf } from "../../../my-spools/__tests__/fixtures";

const groups = shelf.groups.map((group) => ({
  ...group,
  spools: group.spools.map((spool) =>
    spool.code === "M2FZC" ? { ...spool, place: place("dryer", "Dry bay", "D42") } : { ...spool, running_low: false },
  ),
}));
const data = { ...shelf, groups, counts: { ...shelf.counts, running_low: 0, drying: 1 } };
const forRow = (narrow: boolean, search = "") =>
  open(
    `/filament/spools${search}`,
    {
      "GET /api/filament/spools": { body: data },
      "GET /api/filament/spools/used-up": { body: { spools: [archived] } },
      "GET /api/filament/spools/on-order": { body: { spools: ordered } },
    },
    { narrow },
  );
const row = () => within(screen.getByRole("group", { name: "Show" }));
const labels = () =>
  row()
    .getAllByRole("button")
    .map((chip) => chip.textContent);

test("names each choice with its count and leaves out a choice with none", async () => {
  await forRow(false);
  await waitFor(() =>
    expect(labels()).toEqual(["Spools · 3", "In printers · 1", "In dryers · 1", "Used up · 1", "On order · 3"]),
  );
});

test("on a phone it is shorter and leaves In printers and In dryers to the tiles", async () => {
  await forRow(true);
  await waitFor(() => expect(labels()).toEqual(["Spools 3", "Used up 1", "On order 3"]));
});

test("marks the choice in use and picks another", async () => {
  const { user } = await forRow(false, "?in=dryers");
  const current = await screen.findByRole("button", { name: "In dryers · 1" });
  expect(current.getAttribute("aria-pressed")).toBe("true");
  expect(row().getByRole("button", { name: "Spools · 3" }).getAttribute("aria-pressed")).toBe("false");
  await user.click(row().getByRole("button", { name: "In printers · 1" }));
  expect(window.location.search).toBe("?in=printers");
  await user.click(await row().findByRole("button", { name: "Used up · 1" }));
  expect(window.location.search).toBe("?used=true");
  await user.click(await row().findByRole("button", { name: "On order · 3" }));
  expect(window.location.search).toBe("?ordered=true");
});
