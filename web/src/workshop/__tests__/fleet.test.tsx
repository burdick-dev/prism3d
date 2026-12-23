import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../__tests__/as-admin";
import { WorkshopScreen } from "../screen";
import { coreOneModel, genericModel, printer, x1cModel } from "./fixtures";
import { workshop } from "./workshop-api";

const x1 = { ...x1cModel, brand: "Bambu Lab" };
const a1 = { ...x1, id: "bambu-a1", name: "Bambu Lab A1" };
const core = { ...coreOneModel, brand: "Prusa" };
const fleet = [
  printer({ id: "6", name: "Bench", model: a1, location: "Workshop" }),
  printer({ id: "5", name: "Voron", model: genericModel, status: "unavailable", job_state: "printing" }),
  printer({
    id: "3",
    name: "West",
    model: x1,
    location: "Lab",
    job_state: "printing",
    remaining_seconds: 600,
    print_duration: 6000,
  }),
  printer({ id: "2", name: "Core", model: core, location: "Workshop", job_state: "paused" }),
  printer({
    id: "4",
    name: "East",
    model: x1,
    location: "Lab",
    job_state: "printing",
    remaining_seconds: 1800,
    print_duration: 400,
  }),
  printer({ id: "1", name: "Alpha", model: x1, job_state: "printing" }),
];

async function openFleet(printers = fleet) {
  const user = userEvent.setup();
  workshop(printers);
  render(<WorkshopScreen />);
  await screen.findAllByRole("article");
  return user;
}

function names(scope: Pick<typeof screen, "queryAllByRole"> = screen) {
  return scope.queryAllByRole("article").map((card) => within(card).getByRole("heading", { level: 2 }).textContent);
}

function tile(name: string, checked?: boolean) {
  return within(screen.getByRole("region", { name: "Fleet" })).getByRole("button", {
    name,
    ...(checked === undefined ? {} : { pressed: checked }),
  });
}

test("shows the whole fleet in priority order and filters it by the same statuses as the counts", async () => {
  const user = await openFleet();
  expect(names()).toEqual(["Core", "Alpha", "East", "West", "Bench", "Voron"]);
  expect(tile("All printers: 6", true)).toBeTruthy();
  for (const [label, shown] of [
    ["Needs attention: 1", ["Core"]],
    ["Printing: 3", ["West", "East", "Alpha"]],
    ["Idle: 1", ["Bench"]],
    ["Offline: 1", ["Voron"]],
  ] as const) {
    await user.click(tile(label));
    expect(tile(label, true)).toBeTruthy();
    const count = shown.length === 1 ? "1 printer" : `${shown.length} printers`;
    expect(screen.getByRole("heading", { name: count })).toBeTruthy();
    expect(names()).toEqual([...shown]);
    expect(tile("All printers: 6", false)).toBeTruthy();
  }
});

test("a printer still running with an error that requires action appears in Needs attention, not Printing", async () => {
  const stuck = printer({
    id: "7",
    name: "Zulu",
    job_state: "printing",
    errors: [
      {
        message: "filament.ran_out",
        category: "filament",
        level: "act",
        place: "job",
        title: "Filament ran out",
        detail: "Load filament before resuming.",
      },
    ],
  });
  const user = await openFleet([...fleet, stuck]);
  expect(names()).toEqual(["Core", "Zulu", "Alpha", "East", "West", "Bench", "Voron"]);
  await user.click(tile("Needs attention: 2"));
  expect(names()).toEqual(["Core", "Zulu"]);
  await user.click(tile("Printing: 3"));
  expect(names()).toEqual(["West", "East", "Alpha"]);
});

test("Hide offline only affects All printers and an empty status stays selectable", async () => {
  const user = await openFleet(fleet.filter((p) => p.name !== "Core"));
  await user.click(screen.getByRole("checkbox", { name: "Hide offline" }));
  expect(names()).toEqual(["Alpha", "East", "West", "Bench"]);
  await user.click(tile("Offline: 1"));
  expect(names()).toEqual(["Voron"]);
  expect(screen.queryByRole("checkbox", { name: "Hide offline" })).toBeNull();
  await user.click(tile("Needs attention: 0"));
  expect(screen.getByRole("heading", { name: "No printers need attention" })).toBeTruthy();
  await user.click(tile("All printers: 5"));
  expect(screen.getByRole("checkbox", { name: "Hide offline", checked: true })).toBeTruthy();
  expect(names()).toEqual(["Alpha", "East", "West", "Bench"]);
});

test("offers all four time orders only while Printing is selected", async () => {
  const user = await openFleet();
  expect(screen.queryByRole("combobox", { name: "Sort printing jobs" })).toBeNull();
  await user.click(tile("Printing: 3"));
  const sort = screen.getByRole("combobox", { name: "Sort printing jobs" });
  expect(names()).toEqual(["West", "East", "Alpha"]);
  for (const [label, order] of [
    ["Finishing latest", ["East", "West", "Alpha"]],
    ["Shortest estimated total", ["East", "West", "Alpha"]],
    ["Longest estimated total", ["West", "East", "Alpha"]],
  ] as const) {
    await user.selectOptions(sort, label);
    expect(names()).toEqual([...order]);
  }
});

test("estimated total stays unknown when the printer supplies a remainder but no elapsed time", async () => {
  const user = await openFleet([
    ...fleet,
    printer({ id: "7", name: "Remainder only", job_state: "printing", remaining_seconds: 10 }),
    printer({ id: "8", name: "From progress", job_state: "printing", job_progress: 0.5, print_duration: 900 }),
  ]);
  await user.click(tile("Printing: 5"));
  expect(names()).toEqual(["Remainder only", "West", "From progress", "East", "Alpha"]);
  expect(screen.queryByText(/^Estimated total/)).toBeNull();
  await user.selectOptions(screen.getByRole("combobox", { name: "Sort printing jobs" }), "Shortest estimated total");
  expect(names()).toEqual(["From progress", "East", "West", "Alpha", "Remainder only"]);
  expect(screen.getByText("Estimated total: 30 m")).toBeTruthy();
  expect(screen.getByText("Estimated total: 37 m")).toBeTruthy();
  expect(screen.getByText("Estimated total: 1 h 50 m")).toBeTruthy();
  expect(screen.getAllByText("Estimated total unavailable")).toHaveLength(2);
});

test("recovers when Hide offline hides the only printer", async () => {
  const user = await openFleet(fleet.filter((p) => p.status === "unavailable"));
  await user.click(screen.getByRole("checkbox", { name: "Hide offline" }));
  expect(screen.getByRole("heading", { name: "No matching printers" })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Show offline printers" }));
  expect(names()).toEqual(["Voron"]);
});

test("uses catalog model and brand, and puts unassigned locations last", async () => {
  const user = await openFleet();
  const by = screen.getByRole("combobox", { name: "Group by" });
  await user.selectOptions(by, "Printer model");
  expect(names(within(screen.getByRole("region", { name: "Bambu Lab X1 Carbon" })))).toEqual(["Alpha", "East", "West"]);
  await user.selectOptions(by, "Brand");
  expect(names(within(screen.getByRole("region", { name: "Bambu Lab" })))).toEqual(["Alpha", "East", "West", "Bench"]);
  expect(names(within(screen.getByRole("region", { name: "Unknown brand" })))).toEqual(["Voron"]);
  await user.selectOptions(by, "Location");
  expect(names()).toEqual(["East", "West", "Core", "Bench", "Alpha", "Voron"]);
  expect(names(within(screen.getByRole("region", { name: "No location" })))).toEqual(["Alpha", "Voron"]);
});

test("hides Group by when a status shows at most one printer", async () => {
  const user = await openFleet(fleet.filter((printer) => printer.name !== "Core"));
  await user.click(tile("Idle: 1"));
  expect(names()).toEqual(["Bench"]);
  expect(Boolean(screen.queryByRole("combobox", { name: "Group by" }))).toBe(false);
  await user.click(tile("Needs attention: 0"));
  expect(Boolean(screen.queryByRole("combobox", { name: "Group by" }))).toBe(false);
  await user.click(tile("All printers: 5"));
  expect(screen.getByRole("combobox", { name: "Group by" })).toBeTruthy();
});

test("can clear Only show when a group narrows the view to one printer", async () => {
  const user = await openFleet();
  await user.selectOptions(screen.getByRole("combobox", { name: "Group by" }), "Brand");
  await user.selectOptions(screen.getByRole("combobox", { name: "Only show" }), "Prusa");
  expect(names()).toEqual(["Core"]);
  expect(Boolean(screen.queryByRole("combobox", { name: "Group by" }))).toBe(false);
  expect(screen.getByText("Only show: Prusa")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Show all groups" }));
  expect(names()).toHaveLength(6);
  expect(screen.getByRole("combobox", { name: "Group by" })).toBeTruthy();
});

test("combines group and status filters, and lets a person clear an empty group restriction", async () => {
  const user = await openFleet();
  await user.selectOptions(screen.getByRole("combobox", { name: "Group by" }), "Brand");
  await user.selectOptions(screen.getByRole("combobox", { name: "Only show" }), "Bambu Lab");
  await user.click(tile("Offline: 1"));
  expect(screen.getByRole("heading", { name: "No matching printers" })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Show all brands" }));
  expect(tile("Offline: 1", true)).toBeTruthy();
  expect(names()).toEqual(["Voron"]);
});

test("does not silently widen a group filter when its last printer is removed", async () => {
  const lab = printer({ id: "1", name: "Bench", location: "Lab" });
  const other = printer({ id: "2", name: "Spare", location: "Workshop" });
  const api = workshop([lab, other]);
  api.route("DELETE /api/printers/1", () => {
    api.route("GET /api/printers", { body: [other] });
    return { status: 204 };
  });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await screen.findByRole("heading", { name: "Bench" });
  await user.selectOptions(screen.getByRole("combobox", { name: "Group by" }), "Location");
  await user.selectOptions(screen.getByRole("combobox", { name: "Only show" }), "Lab");
  await user.click(screen.getByRole("button", { name: "Actions for Bench" }));
  await user.click(screen.getByRole("button", { name: "Remove printer" }));
  await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Remove printer" }));
  expect(await screen.findByRole("heading", { name: "No matching printers" })).toBeTruthy();
  expect(Boolean(screen.queryByRole("combobox", { name: "Group by" }))).toBe(false);
  expect(screen.getByText("No printers in Lab match this view.")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Show all locations" }));
  expect(names()).toEqual(["Spare"]);
});

test("searches across groups and offline printers and restores status, group and sort when cleared", async () => {
  const user = await openFleet();
  await user.click(screen.getByRole("checkbox", { name: "Hide offline" }));
  await user.click(tile("Printing: 3"));
  await user.selectOptions(screen.getByRole("combobox", { name: "Group by" }), "Location");
  await user.selectOptions(screen.getByRole("combobox", { name: "Only show" }), "Lab");
  await user.selectOptions(screen.getByRole("combobox", { name: "Sort printing jobs" }), "Finishing latest");
  expect(names()).toEqual(["East", "West"]);
  await user.type(screen.getByRole("textbox", { name: "Find a printer" }), " vOR ");
  expect(names()).toEqual(["Voron"]);
  expect(screen.queryByRole("region", { name: "No location" })).toBeNull();
  expect(screen.queryByRole("combobox", { name: "Group by" })).toBeNull();
  expect((tile("All printers: 6") as HTMLButtonElement).disabled).toBe(true);
  await user.click(screen.getByRole("button", { name: "Clear search" }));
  expect(tile("Printing: 3", true)).toBeTruthy();
  expect(names(within(screen.getByRole("region", { name: "Lab" })))).toEqual(["East", "West"]);
});

test("matches catalog model names even for offline printers with a different custom name", async () => {
  const user = await openFleet();
  await user.click(tile("Printing: 3"));
  const search = screen.getByRole("textbox", { name: "Find a printer" });
  await user.type(search, "  MoOnRaKeR ");
  expect(names()).toEqual(["Voron"]);
  await user.clear(search);
  await user.type(search, "x1 CARBON");
  expect(names()).toEqual(["Alpha", "East", "West"]);
});

test("shows a single empty message for a search with no name or model match", async () => {
  const user = await openFleet();
  await user.type(screen.getByRole("textbox", { name: "Find a printer" }), "zz");
  expect(screen.getByRole("heading", { name: "No matching printers" })).toBeTruthy();
  expect(Boolean(screen.queryByRole("heading", { name: "0 printers found" }))).toBe(false);
  expect(screen.getByText("Try another printer name or model.")).toBeTruthy();
});
