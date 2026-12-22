import { expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { printer } from "../../workshop/__tests__/fixtures";
import { noDetails } from "../../workshop/data/details";
import { defaultOverlay } from "../options";
import { OverlayPreview, previewData } from "../preview";

test("preview uses current job facts and active tool, dropping stale details on state changes", () => {
  const details = { ...noDetails, layer: 3, total_layers: 7 };
  const running = printer({
    job_state: "printing",
    job_name: " customers/private\\cube.gcode ",
    job_progress: 0.4,
    remaining_seconds: 100,
    details,
    nozzle_temp: 188,
    toolheads: [{ label: "T1", temperature: 230, active: true, target: 230 }],
    chamber_temp: 35,
    bed_temp: 50,
  });
  const identity = { name: "U1", model: "Snapmaker U1" };
  const heaters = { nozzle: 230, chamber: 35, bed: 50 };
  const job = { file: "cube.gcode", layer: 3, total_layers: 7 };
  expect(previewData(running)).toEqual({
    ...identity,
    ...heaters,
    ...job,
    status: "Printing",
    progress: 40,
    left: 100,
  });
  expect(previewData({ ...running, details: { ...details, preparing: "Homing" } })).toEqual({
    ...identity,
    ...heaters,
    ...job,
    status: "Preparing",
  });
  expect(previewData({ ...running, status: "unavailable" })).toEqual({ ...identity, status: "Offline" });
  expect(previewData({ ...running, job_state: "standby" })).toEqual({ ...identity, ...heaters, status: "Idle" });
});

test("the preview starts only by request and never opens a personal camera", () => {
  const camera = { kind: "mjpeg" as const, shown: "Bench" };
  const props = { printer: printer({ camera, camera_rotation: 90 }), options: defaultOverlay };
  const { rerender } = render(<OverlayPreview {...props} playing={false} />);
  const image = () => screen.queryByRole<HTMLImageElement>("img", { name: "Live camera" });
  expect(image()).toBeNull();
  rerender(<OverlayPreview {...props} playing />);
  expect(image()?.src).toEndWith("/api/printers/1/camera/mjpeg?fps=5");
  const buddy = { printerId: "personal", cameraId: "private" };
  rerender(<OverlayPreview {...props} printer={printer({ camera: { ...camera, buddy } })} playing />);
  expect(image()).toBeNull();
});
