import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { coreOneModel, genericModel, printer } from "../../__tests__/fixtures";
import { PrinterCard } from "../printer-card";

function actions() {
  return { busy: false, onEdit() {}, onRemove() {}, onControl() {}, onStop() {} };
}

const toolheads = ["T1", "T2", "T3", "T4"].map((label, index) => ({
  label,
  temperature: index === 1 ? 210 : 22,
  target: 0,
  active: index === 1,
}));

describe("a printer card", () => {
  test("a printing U1 shows its job, four toolheads with the active one, bed, chamber, and slots", () => {
    render(
      <PrinterCard
        printer={printer({
          name: "U1",
          job_state: "printing",
          job_name: "drawer-pull.gcode",
          job_progress: 0.64,
          print_duration: 7680,
          toolheads,
          bed_temp: 60,
          chamber_temp: 35,
          slots: [
            { index: 1, loaded: true, material: "PLA", color: "#FF8800" },
            { index: 2, loaded: false, material: null, color: null },
          ],
        })}
      />,
    );
    expect(screen.getByRole("heading", { name: "U1" })).toBeTruthy();
    expect(screen.getByText("Snapmaker U1")).toBeTruthy();
    expect(screen.getByText("Printing")).toBeTruthy();
    expect(screen.getByText("64%")).toBeTruthy();
    expect(screen.getByText("drawer-pull.gcode")).toBeTruthy();
    expect(screen.getByRole("progressbar", { name: "Job progress" }).getAttribute("aria-valuenow")).toBe("64");
    expect(screen.getByText("1 h 12 m left")).toBeTruthy();
    expect(screen.getByText(/^done /)).toBeTruthy();
    for (const label of ["T1", "T2", "T3", "T4", "Bed", "Chamber"]) expect(screen.getByText(label)).toBeTruthy();
    expect(screen.getByText("210°")).toBeTruthy();
    // The active toolhead says so; it is still cooling from 210°, and the others are off.
    expect(screen.getByText("active · cooling")).toBeTruthy();
    expect(screen.getAllByText("off")).toHaveLength(3);
    expect(screen.getByText("PLA")).toBeTruthy();
    expect(screen.getByText("Empty")).toBeTruthy();
  });

  test("an offline printer says so and shows no stale readings or slots", () => {
    render(
      <PrinterCard
        printer={printer({
          status: "unavailable",
          toolheads,
          chamber_temp: 35,
          slots: [{ index: 1, loaded: true, material: "PLA", color: null }],
        })}
      />,
    );
    expect(screen.getByText("Offline")).toBeTruthy();
    expect(screen.getByText("Not reporting")).toBeTruthy();
    expect(screen.queryByRole("heading", { name: "Temperatures" })).toBeNull();
    expect(screen.queryByText("PLA")).toBeNull();
  });

  test("a single-nozzle printer shows its model and one nozzle", () => {
    render(<PrinterCard printer={printer({ model: genericModel, nozzle_temp: 200 })} />);
    expect(screen.getByText(genericModel.name)).toBeTruthy();
    expect(screen.getByText("Nozzle")).toBeTruthy();
    expect(screen.queryByText("T1")).toBeNull();
  });

  test("a Prusa shows its model and one nozzle", () => {
    render(
      <PrinterCard
        printer={printer({
          model: coreOneModel,
          toolheads: [{ label: "T1", temperature: 214.9, target: 215, active: false }],
          bed_temp: 59.5,
        })}
      />,
    );
    expect(screen.getByText(coreOneModel.name)).toBeTruthy();
    expect(screen.getByText("Nozzle")).toBeTruthy();
    expect(screen.getByText("215°")).toBeTruthy();
    expect(screen.getByText("at 215°")).toBeTruthy();
    expect(screen.queryByText("Chamber")).toBeNull();
  });

  test("offers its actions only when the screen can act on them", () => {
    const { rerender } = render(<PrinterCard printer={printer({ name: "U1" })} />);
    expect(screen.queryByRole("button", { name: "Actions for U1" })).toBeNull();
    rerender(<PrinterCard printer={printer({ name: "U1" })} actions={actions()} />);
    expect(screen.getByRole("button", { name: "Actions for U1" })).toBeTruthy();
  });

  test("gives a job name its whole text as a title, for when the card cuts it short", () => {
    const name = "enclosure-lid-with-hinges-and-cable-pass-through-v12-final.gcode";
    render(<PrinterCard printer={printer({ name: "U1", job_state: "printing", job_name: name, job_progress: 0.2 })} />);
    const job = screen.getByText(name);
    expect(job.getAttribute("title")).toBe(name);
  });
});
