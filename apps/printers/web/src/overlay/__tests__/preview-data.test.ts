import { expect, test } from "bun:test";
import type { OverlayPrinter } from "../../settings/overlay-api";
import { previewData } from "../preview-data";

test("the builder projects running job facts and active tool, dropping stale details when state changes", () => {
  const running: OverlayPrinter = {
    id: "example",
    name: "Bench",
    model: { name: "Example model" },
    job_state: "printing",
    job_name: " customers/private\\cube.gcode ",
    job_progress: 0.4,
    remaining_seconds: 100,
    details: { layer: 3, total_layers: 7 },
    nozzle_temp: 188,
    toolheads: [{ temperature: 230, active: true }],
    chamber_temp: 35,
    bed_temp: 50,
  };
  const identity = { name: "Bench", model: "Example model" };
  const heat = { nozzle: 230, chamber: 35, bed: 50 };
  const job = { file: "cube.gcode", layer: 3, total_layers: 7 };
  expect(previewData(running)).toEqual({ ...identity, ...heat, ...job, status: "Printing", progress: 40, left: 100 });
  expect(previewData({ ...running, details: { ...running.details, preparing: "Homing" } })).toEqual({
    ...identity,
    ...heat,
    ...job,
    status: "Preparing",
  });
  expect(previewData({ ...running, status: "unavailable" })).toEqual({ ...identity, status: "Offline" });
  expect(previewData({ ...running, job_state: "standby" })).toEqual({ ...identity, ...heat, status: "Idle" });
});
