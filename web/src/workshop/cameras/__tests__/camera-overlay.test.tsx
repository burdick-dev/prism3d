import { expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { printer } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import { CameraPrintOverlay } from "../camera-overlay";

test("a job at zero percent shows its progress, time, file, and layer", () => {
  const printing = printer({
    job_state: "printing",
    job_name: " gear.gcode ",
    job_progress: 0,
    remaining_seconds: 1800,
    details: { ...noDetails, layer: 1, total_layers: 30 },
  });
  render(<CameraPrintOverlay printer={printing} light={null} />);
  expect(screen.getByText("0% · 30 min left")).toBeTruthy();
  expect(screen.getByText("gear.gcode · Layer 1 of 30")).toBeTruthy();
  expect(screen.getByRole("progressbar", { name: "Job progress", value: { now: 0 } })).toBeTruthy();
});

test("a preparing job shows the step and file instead of progress", () => {
  const preparing = printer({
    job_state: "printing",
    job_name: "gear.gcode",
    job_progress: 0.25,
    remaining_seconds: 1800,
    details: { ...noDetails, preparing: "Homing" },
  });
  render(<CameraPrintOverlay printer={preparing} light={null} />);
  expect(screen.getByText("Homing")).toBeTruthy();
  expect(screen.getByText("gear.gcode")).toBeTruthy();
  expect(screen.queryByRole("progressbar", { name: "Job progress" })).toBeNull();
});

test("an offline camera does not show the last job's details or progress", () => {
  const offline = printer({ status: "unavailable", job_state: "printing", job_name: "gear.gcode", job_progress: 0.5 });
  render(<CameraPrintOverlay printer={offline} light={null} />);
  expect(screen.getByText("Not reporting")).toBeTruthy();
  expect(screen.queryByText("gear.gcode")).toBeNull();
  expect(screen.queryByRole("progressbar", { name: "Job progress" })).toBeNull();
});
