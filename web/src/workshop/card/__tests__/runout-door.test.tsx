import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import { printer } from "../../__tests__/fixtures";
import { clockAt } from "../../data/card-text";
import { noDetails } from "../../data/details";
import type { PrinterError } from "../../data/errors";
import type { Slot } from "../../data/printers";
import { PrinterCard } from "../printer-card";

const ranOut: PrinterError = {
  message: "filament.ran_out",
  category: "filament",
  level: "act",
  place: "job",
  title: "Filament ran out",
  detail: "Load the same filament, then resume.",
  code: "HMS 0700-2100-0002-0001",
  slot: { unit: 0, index: 2 },
};

const doorOpen = (level: PrinterError["level"]): PrinterError => ({
  message: "enclosure.door_open",
  category: "enclosure",
  level,
  place: "door",
  title: "Door is open",
  detail: "Close the door.",
});

const filament = { name: null, id: null, nozzle_min: null, nozzle_max: null, k: null };
const slots: Slot[] = [
  {
    index: 1,
    loaded: true,
    material: "PLA",
    color: "#FFFFFF",
    unit: 0,
    filament: { ...filament, color_name: "White" },
  },
  {
    index: 2,
    loaded: true,
    material: "PETG",
    color: "#0055FF",
    unit: 0,
    filament: { ...filament, color_name: "Blue" },
  },
];
const details = { ...noDetails, units: [{ name: "AMS 1", humidity: null, temperature: null }] };
const job = { job_name: "bracket.gcode", job_progress: 0.42, remaining_seconds: 3600 };

/** Filament runs out (Figma, Event workflows). */
describe("a printer card when filament runs out", () => {
  test("says it is waiting for filament, names the slot and what to load, and shows that slot empty", () => {
    render(<PrinterCard printer={printer({ ...job, job_state: "paused", slots, details, errors: [ranOut] })} />);
    expect(screen.getByText("Waiting for filament")).toBeTruthy();
    expect(screen.queryByText("1 h left")).toBeNull();
    const panel = screen.getByRole("region", { name: "Filament ran out" });
    expect(within(panel).getByText("AMS 1 · slot 2 · PETG Blue. Load the same filament, then resume.")).toBeTruthy();
    const ams = screen.getByRole("region", { name: "AMS 1" });
    expect(within(ams).getByText("Empty")).toBeTruthy();
    expect(within(ams).getByText(", ran out")).toBeTruthy();
    expect(within(ams).queryByText("PETG")).toBeNull();
    expect(within(ams).getByText("PLA")).toBeTruthy();
  });

  test("without the slot, it says what to do and leaves the filament list as the printer reports it", () => {
    const unplaced = { ...ranOut, slot: undefined };
    render(<PrinterCard printer={printer({ ...job, job_state: "paused", slots, details, errors: [unplaced] })} />);
    expect(screen.getByText("Waiting for filament")).toBeTruthy();
    const panel = screen.getByRole("region", { name: "Filament ran out" });
    expect(within(panel).getByText("Load the same filament, then resume.")).toBeTruthy();
    expect(within(screen.getByRole("region", { name: "AMS 1" })).getByText("PETG")).toBeTruthy();
  });

  test("a paused job with another error keeps its usual headline", () => {
    const hot = { ...doorOpen("act"), message: "temperature.chamber_hot", title: "Chamber is too hot" };
    render(<PrinterCard printer={printer({ ...job, job_state: "paused", errors: [hot] })} />);
    expect(screen.queryByText("Waiting for filament")).toBeNull();
  });
});

/** Door opens during a print (Figma, Event workflows). */
describe("a printer card when the door opens during a print", () => {
  const opened = Date.UTC(2026, 11, 10, 19, 21) / 1000;
  const open = { ...noDetails, door_open: true };

  test("marks the Door fact and says when it opened, without a panel", () => {
    const shown = printer({ ...job, job_state: "printing", details: open, errors: [doorOpen("check")] });
    render(<PrinterCard printer={{ ...shown, door_opened_at: opened }} />);
    const door = screen.getByRole("listitem", { name: "Door open" });
    expect(door.className).toBe("warn");
    expect(door.textContent).toBe("Door open");
    const line = screen.getAllByText(`Door opened ${clockAt(opened)}`);
    expect(line.map((shown) => shown.className)).toEqual(["job-detail", "visually-hidden"]);
    expect(screen.queryByRole("region", { name: "Door is open" })).toBeNull();
  });

  test("once the printer pauses for it, the door is an Act panel", () => {
    const shown = printer({ ...job, job_state: "paused", details: open, errors: [doorOpen("act")] });
    render(<PrinterCard printer={{ ...shown, door_opened_at: opened }} />);
    const panel = screen.getByRole("region", { name: "Door is open" });
    expect(within(panel).getByText("Act")).toBeTruthy();
    expect(within(panel).getByText("Close the door.")).toBeTruthy();
    expect(screen.getByRole("status").textContent).toBe("Act: Door is open");
  });

  test("an open door with no job is only a fact", () => {
    render(<PrinterCard printer={printer({ details: open })} />);
    const door = screen.getByRole("listitem", { name: "Door open" });
    expect(door.textContent).toBe("Open");
    expect(door.className).toBe("");
    expect(screen.queryByText(/Door opened/)).toBeNull();
  });
});
