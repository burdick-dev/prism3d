import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import { nth } from "../../../__tests__/items";
import { printer } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import type { Printer, PrinterModel } from "../../data/printers";
import { PrinterCard } from "../printer-card";

const h3cModel: PrinterModel = {
  id: "bambu-h3c",
  name: "Bambu Lab H3C",
  description: "Enclosed toolchanger",
  protocol: "bambu",
  drawing: "toolchanger",
};

/** An element whose whole text, including text only screen readers get, is `text`. */
function spoken(text: string) {
  return (_: string, element: Element | null) =>
    element?.textContent === text && [...element.children].every((child) => child.textContent !== text);
}

const colors = ["#1F4FBF", "#F2F2F2", "#8A7360", "#111111", "#6E7A4C", null];

function h3c(overrides: Partial<Printer> = {}) {
  return printer({
    name: "h3c",
    model: h3cModel,
    job_state: "complete",
    job_name: "Mount Rainier 400 Piece 3D Jigsaw Puzzle",
    job_progress: 1,
    bed_temp: 19,
    chamber_temp: 23,
    slots: [
      { index: 1, loaded: true, material: "PLA", color: "#1F4FBF", unit: 0, remaining: 94 },
      { index: 2, loaded: false, material: null, color: null, unit: 0 },
      { index: 1, loaded: true, material: "PETG", color: "#00AE42", external: true },
    ],
    details: {
      ...noDetails,
      layer: 212,
      total_layers: 212,
      plate: 10,
      wifi_dbm: -56,
      door_open: false,
      fans: [
        { label: "Part", percent: 0 },
        { label: "Auxiliary", percent: 40 },
      ],
      nozzles: colors.map((color, index) => ({ label: `${index + 1}`, diameter: 0.4, color, active: index === 0 })),
      units: [{ name: "AMS 3H", humidity: 34, temperature: 21.9 }],
    },
    ...overrides,
  });
}

describe("a printer card's detail", () => {
  test("shows the printer's signal and door, and no notices chip while it has no messages", () => {
    render(<PrinterCard printer={h3c()} />);
    const facts = screen.getByRole("list", { name: "Printer facts" });
    expect(
      within(facts)
        .getAllByRole("listitem")
        .map((item) => item.getAttribute("aria-label")),
    ).toEqual(["Wi-Fi signal −56 dBm", "Door closed"]);
    expect(screen.queryByRole("button", { name: /notice/ })).toBeNull();
  });

  test("shows the reported dBm without a visible Wi-Fi label or a control", () => {
    render(<PrinterCard printer={h3c()} />);
    const signal = screen.getByRole("listitem", { name: "Wi-Fi signal −56 dBm" });
    expect(signal.textContent).toBe("−56 dBm");
    expect(within(signal).queryByRole("button")).toBeNull();
  });

  test("shows the closed door as a passive state label", () => {
    render(<PrinterCard printer={h3c()} />);
    const door = screen.getByRole("listitem", { name: "Door closed" });
    expect(within(door).getByText("Closed")).toBeTruthy();
    expect(within(door).queryByRole("button")).toBeNull();
  });

  test("shows the plate and layer while printing, and how long a finished job took", () => {
    const { rerender } = render(<PrinterCard printer={h3c({ job_state: "printing", job_progress: 0.5 })} />);
    expect(screen.getByText("Plate 10 · layer 212 of 212")).toBeTruthy();
    rerender(<PrinterCard printer={h3c({ print_duration: 2700 })} />);
    expect(screen.getByText("Finished")).toBeTruthy();
    expect(screen.getByText("Took 45 m")).toBeTruthy();
    expect(screen.queryByText("Plate 10 · layer 212 of 212")).toBeNull();
  });

  test("lists every toolhead with its nozzle size and marks the one in use", () => {
    render(<PrinterCard printer={h3c()} />);
    const tools = within(screen.getByRole("heading", { name: "Toolheads" }).parentElement as HTMLElement);
    const items = tools.getAllByRole("listitem");
    expect(items).toHaveLength(6);
    expect(items.filter((item) => item.getAttribute("aria-current") === "true")).toEqual([nth(items, 0)]);
    expect(within(nth(items, 0)).getByText(spoken("0.4 mm nozzle"))).toBeTruthy();
  });

  test("shows each fan's speed", () => {
    render(<PrinterCard printer={h3c()} />);
    const fans = within(screen.getByRole("heading", { name: "Fans" }).parentElement as HTMLElement);
    expect(fans.getByText("Auxiliary")).toBeTruthy();
    expect(fans.getByText("40%")).toBeTruthy();
  });

  test("groups filament by unit with its humidity and temperature, then external spools", () => {
    render(<PrinterCard printer={h3c()} />);
    const unit = within(screen.getByRole("region", { name: "AMS 3H" }));
    expect(unit.getByText(spoken("Humidity 34%"))).toBeTruthy();
    expect(unit.getByText(spoken("Temperature 21.9°"))).toBeTruthy();
    expect(unit.getByText("PLA")).toBeTruthy();
    expect(unit.getByText(spoken("94% left"))).toBeTruthy();
    expect(unit.getByText("Empty")).toBeTruthy();
    const external = within(screen.getByRole("region", { name: "External" }));
    expect(external.getByText("PETG")).toBeTruthy();
    expect(external.queryByText(/left/)).toBeNull();
  });

  test("an offline printer shows none of it", () => {
    render(<PrinterCard printer={h3c({ status: "unavailable" })} />);
    expect(screen.queryByRole("list", { name: "Printer facts" })).toBeNull();
    expect(screen.queryByText("Plate 10 · layer 212 of 212")).toBeNull();
    for (const title of ["Toolheads", "Fans", "Filament"])
      expect(screen.queryByRole("heading", { name: title })).toBeNull();
  });

  test("a printer that reports none of it keeps its plain card", () => {
    render(<PrinterCard printer={printer({ name: "U1", details: undefined })} />);
    expect(screen.queryByRole("list", { name: "Printer facts" })).toBeNull();
    for (const title of ["Toolheads", "Fans"]) expect(screen.queryByRole("heading", { name: title })).toBeNull();
  });
});
