import { describe, expect, mock, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { nth } from "../../../__tests__/items";
import { printer } from "../../__tests__/fixtures";
import { clockAt } from "../../data/card-text";
import { noDetails } from "../../data/details";
import type { Printer } from "../../data/printers";
import type { Outcome } from "../../data/requests";
import { PrinterCard } from "../printer-card";

const ended = 1_765_300_320;

function card(overrides: Partial<Printer>, answer: Outcome = { ok: true }) {
  const onPlateCleared = mock(async () => answer);
  const actions = { busy: false, onEdit() {}, onRemove() {}, onControl() {}, onStop() {}, onPlateCleared };
  render(<PrinterCard printer={printer({ name: "H2D", job_name: "Bracket", ...overrides })} actions={actions} />);
  return { job: within(screen.getByRole("region", { name: "Job" })), onPlateCleared };
}

describe("a job before its first layer", () => {
  test("says Preparing and the printer's step, with a moving bar and no percent", () => {
    const { job } = card({
      job_state: "printing",
      job_progress: 0,
      details: { ...noDetails, layer: 0, total_layers: 268, preparing: "Auto bed levelling" },
    });
    expect(job.getByText("Preparing")).toBeTruthy();
    expect(job.getByText("Auto bed levelling")).toBeTruthy();
    expect(job.queryByText("0%")).toBeNull();
    expect(job.queryByText(/Layer 0/)).toBeNull();
    expect(job.getByRole("progressbar", { name: "Preparing" })).toBeTruthy();
  });

  test("counts the step among the planned ones, and says when the job started", () => {
    const { job } = card({
      job_state: "printing",
      job_progress: 0,
      job_started_at: ended,
      details: { ...noDetails, layer: 0, preparing: "Auto bed levelling", preparing_step: [2, 4] },
    });
    expect(job.getByText("Step 2 of 4")).toBeTruthy();
    expect(job.getByText(`Started ${clockAt(ended)}`)).toBeTruthy();
  });

  test("without a list of steps or a start, says neither", () => {
    const { job } = card({
      job_state: "printing",
      job_progress: 0,
      details: { ...noDetails, layer: 0, preparing: "Auto bed levelling" },
    });
    expect(job.queryByText(/^Step /)).toBeNull();
    expect(job.queryByText(/^Started/)).toBeNull();
  });
});

describe("a job a person paused", () => {
  const paused = ended - 600;
  const held = [{ label: "Left", temperature: 219.6, target: 220, active: true }];

  test("says at which layer and when it paused, and that the nozzle is held hot", () => {
    const { job } = card({
      job_state: "paused",
      job_progress: 0.42,
      paused_at: paused,
      toolheads: held,
      details: { ...noDetails, layer: 112, total_layers: 268 },
    });
    expect(job.getByText("Paused at layer 112")).toBeTruthy();
    expect(job.getByText(clockAt(paused))).toBeTruthy();
    expect(job.getByText("Nozzle held at 220°")).toBeTruthy();
    expect(job.queryByText(/left$/)).toBeNull();
  });

  test("with no layer, says when it paused; with the nozzle let cool, the plate and layer line", () => {
    const { job } = card({
      job_state: "paused",
      job_progress: 0.42,
      paused_at: paused,
      toolheads: [{ ...nth(held, 0), target: 0 }],
      details: { ...noDetails, plate: 2 },
    });
    expect(job.getByText(`Paused at ${clockAt(paused)}`)).toBeTruthy();
    expect(job.queryByText(/held at/)).toBeNull();
    expect(job.getByText("Plate 2")).toBeTruthy();
  });

  test("a pause Prism3D did not see, with no layer, keeps the time left", () => {
    const { job } = card({ job_state: "paused", job_progress: 0.42, remaining_seconds: 5400 });
    expect(job.queryByText(/^Paused at/)).toBeNull();
    expect(job.getByText("1 h 30 m left")).toBeTruthy();
  });
});

describe("a job that ended", () => {
  test("finished: when it was done, how long it took, and the plate prompt", () => {
    const { job } = card({ job_state: "complete", job_progress: 1, job_ended_at: ended, print_duration: 4620 });
    expect(job.getByText("Finished")).toBeTruthy();
    expect(job.getByText("100%")).toBeTruthy();
    expect(job.getByText(`Done at ${clockAt(ended)}`)).toBeTruthy();
    expect(job.getByText("took 1 h 17 m")).toBeTruthy();
    expect(job.getByText("Clear the plate before the next print")).toBeTruthy();
  });

  test("finished while Prism3D was not watching: no time is made up, only how long it took", () => {
    const { job } = card({ job_state: "complete", job_progress: 1, print_duration: 4620 });
    expect(job.queryByText(/^Done at/)).toBeNull();
    expect(job.getByText("Took 1 h 17 m")).toBeTruthy();
  });

  test("stopped: gray, at which layer and when, and how long it ran", () => {
    const { job } = card({
      job_state: "cancelled",
      job_progress: 0.42,
      job_ended_at: ended,
      print_duration: 2700,
      details: { ...noDetails, layer: 112 },
    });
    expect(job.getByText("Stopped").getAttribute("data-state")).toBe("stopped");
    expect(job.getByText("Stopped at layer 112")).toBeTruthy();
    expect(job.getByText(clockAt(ended))).toBeTruthy();
    expect(job.getByText("Ran 45 m")).toBeTruthy();
    expect(job.getByText("42%")).toBeTruthy();
  });

  test("failed: at which layer, and the plate prompt", () => {
    const { job } = card({ job_state: "error", job_ended_at: ended, details: { ...noDetails, layer: 112 } });
    expect(job.getByText("Failed at layer 112")).toBeTruthy();
    expect(job.getByRole("button", { name: "Plate cleared" })).toBeTruthy();
  });

  test("with no layer, the headline says when it stopped", () => {
    const { job } = card({ job_state: "cancelled", job_ended_at: ended });
    expect(job.getByText(`Stopped at ${clockAt(ended)}`)).toBeTruthy();
  });

  test("Plate cleared is sent, and a refusal stays under the prompt", async () => {
    const { job, onPlateCleared } = card(
      { job_state: "complete" },
      { ok: false, notice: "H2D did not accept that. The card shows what it is doing now." },
    );
    await userEvent.setup().click(job.getByRole("button", { name: "Plate cleared" }));
    expect(onPlateCleared).toHaveBeenCalledTimes(1);
    expect((await job.findByRole("alert")).textContent).toBe(
      "H2D did not accept that. The card shows what it is doing now.",
    );
  });

  test("a card without controls shows the ended job but offers no Plate cleared", () => {
    render(<PrinterCard printer={printer({ job_state: "complete" })} />);
    expect(screen.getByText("Finished")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Plate cleared" })).toBeNull();
  });
});

describe("the plate image", () => {
  test("sits beside the job's name and opens larger, then closes", async () => {
    const { job } = card({ id: "7", job_state: "printing", job_progress: 0.4, plate_image: "f00d" });
    const thumb = job.getByRole("button", { name: "Plate image for Bracket, larger" });
    expect(thumb.querySelector("img")?.getAttribute("src")).toBe("/api/printers/7/plate-image?image=f00d");
    await userEvent.setup().click(thumb);
    const view = screen.getByRole("dialog", { name: "Plate image for Bracket" });
    expect(within(view).getByRole("img", { name: "Bracket on the plate, as the slicer drew it" })).toBeTruthy();
    await userEvent.setup().click(within(view).getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog", { name: "Plate image for Bracket" })).toBeNull();
  });

  test("is not shown when the printer has none", () => {
    const { job } = card({ job_state: "printing", job_progress: 0.4, plate_image: null });
    expect(job.getByText("Bracket")).toBeTruthy();
    expect(job.queryByRole("button", { name: /Plate image/ })).toBeNull();
  });

  test("is not shown once the plate is cleared and the printer is idle", () => {
    const { job } = card({ job_state: "complete", plate_cleared: true, plate_image: "f00d" });
    expect(job.queryByRole("button", { name: /Plate image/ })).toBeNull();
  });
});
