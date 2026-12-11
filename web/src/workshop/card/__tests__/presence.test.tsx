import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { printer } from "../../__tests__/fixtures";
import { clockAt } from "../../data/card-text";
import { noDetails } from "../../data/details";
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

/** Offline, back online, and resumed (Figma, Event workflows). */
describe("a printer card as its printer comes and goes", () => {
  test("an offline printer shows its last job and readings, grayed and timed, never as if live", () => {
    const seen = 1_765_000_000;
    const at = clockAt(seen);
    render(
      <PrinterCard
        printer={printer({
          status: "unavailable",
          job_state: "printing",
          job_name: "bracket.gcode",
          job_progress: 0.42,
          remaining_seconds: 3600,
          toolheads,
          chamber_temp: 35,
          slots: [{ index: 1, loaded: true, material: "PLA", color: null }],
          offline_since: seen,
        })}
        actions={actions()}
      />,
    );
    expect(screen.getByText("Offline")).toBeTruthy();
    expect(screen.getByText(`since ${at}`)).toBeTruthy();
    expect(screen.getByText("Was printing · 42%")).toBeTruthy();
    expect(screen.getByText("bracket.gcode")).toBeTruthy();
    expect(screen.getAllByText(`Trying to reconnect · last seen ${at}`)).toHaveLength(2);
    expect(screen.getByRole("status").textContent).toBe(`Trying to reconnect · last seen ${at}`);
    expect(screen.queryByText(/left$/)).toBeNull();
    expect(screen.queryByRole("progressbar")).toBeNull();
    // Each reading is a dash, with its last value and time under it; nothing opens.
    expect(screen.getAllByText("No reading")).toHaveLength(5);
    expect(screen.getByText(`210° at ${at}`)).toBeTruthy();
    expect(screen.getByText(`35° at ${at}`)).toBeTruthy();
    expect(screen.queryByText("210°")).toBeNull();
    expect(screen.queryByRole("button", { name: /T2/ })).toBeNull();
    expect(screen.queryByText("PLA")).toBeNull();
    expect((screen.getByRole("button", { name: "Pause" }) as HTMLButtonElement).disabled).toBe(true);
  });

  test("an offline printer that was idle says only that it is trying to reconnect", () => {
    render(<PrinterCard printer={printer({ status: "unavailable", job_state: "standby" })} />);
    expect(screen.getByRole("status").textContent).toBe("Trying to reconnect");
    expect(screen.queryByText(/^Was /)).toBeNull();
    expect(screen.queryByText("Ready to print")).toBeNull();
  });

  test("a printer back online says how long it was gone, in place of its plate and layer", () => {
    const back = { job_state: "printing", job_name: "bracket.gcode", job_progress: 0.48 };
    render(<PrinterCard printer={printer({ ...back, offline_for: 240 })} />);
    expect(screen.getByText("Printing")).toBeTruthy();
    expect(screen.getByRole("status").textContent).toBe("Back online · offline for 4 m");
  });

  test("a resumed job says when it resumed and how long it was paused", () => {
    const resumed = 1_765_000_000;
    render(
      <PrinterCard
        printer={printer({
          job_state: "printing",
          job_name: "bracket.gcode",
          job_progress: 0.42,
          resumed_at: resumed,
          paused_for: 180,
        })}
      />,
    );
    expect(screen.getByRole("status").textContent).toBe(`Resumed ${clockAt(resumed)} · paused for 3 m`);
  });

  test("the usual plate and layer line is not announced; the status region waits, empty", () => {
    const details = { ...noDetails, plate: 2, layer: 112, total_layers: 268 };
    render(
      <PrinterCard
        printer={printer({ job_state: "printing", job_name: "bracket.gcode", job_progress: 0.42, details })}
      />,
    );
    expect(screen.getByRole("status").textContent).toBe("");
    expect(screen.getByText(/layer 112/)).toBeTruthy();
  });

  test("the status region stays in place as the printer starts preparing and its plate image arrives", () => {
    const job = { job_state: "printing", job_name: "bracket.gcode", job_progress: 0 };
    const { rerender } = render(<PrinterCard printer={printer(job)} />);
    const region = screen.getByRole("status");
    const preparing = { ...noDetails, preparing: "Auto bed levelling" };
    rerender(<PrinterCard printer={printer({ ...job, details: preparing, offline_for: 240 })} />);
    expect(screen.getByRole("status")).toBe(region);
    expect(region.textContent).toBe("Back online · offline for 4 m");
    // While preparing, the notice still shows under the job.
    expect(screen.getAllByText("Back online · offline for 4 m")).toHaveLength(2);
    rerender(<PrinterCard printer={printer({ ...job, details: preparing, offline_for: 240, plate_image: "k" })} />);
    expect(screen.getByRole("status")).toBe(region);
  });
});
