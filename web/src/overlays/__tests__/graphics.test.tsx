import { expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { type OverlayData, OverlayGraphics } from "../graphics";
import { defaultOverlay } from "../options";

const sample: OverlayData = {
  name: "Atlas",
  model: "Bambu Lab X1 Carbon",
  status: "Printing",
  file: "private.gcode",
  progress: 64,
  layer: 192,
  total_layers: 300,
  left: 4680,
  nozzle: 218.2,
  bed: 60,
  chamber: 33,
};

test("the default artwork shows the approved readings over the supplied video, without unshared details", () => {
  render(
    <OverlayGraphics options={defaultOverlay} data={sample}>
      <span>Camera picture</span>
    </OverlayGraphics>,
  );
  for (const text of [
    "Camera picture",
    "Prism3D",
    "Atlas",
    "Printing",
    "64%",
    "1 h 18 min left",
    "Layer 192 of 300",
    "Nozzle 218°C",
    "Bed 60°C",
  ]) {
    expect(screen.getByText(text)).toBeTruthy();
  }
  expect(screen.getByRole("progressbar", { name: "Job progress", value: { now: 64 } })).toBeTruthy();
  expect(screen.queryByText(/private|Bambu|Chamber/)).toBeNull();
});

test("graphics-only playback removes the camera and recomputes which details to display", () => {
  const { rerender } = render(<OverlayGraphics options={defaultOverlay} data={sample} />);
  rerender(
    <OverlayGraphics
      options={{ ...defaultOverlay, video: false, logo: false, fields: ["model", "file", "chamber"] }}
      data={sample}
    >
      <span>Camera picture</span>
    </OverlayGraphics>,
  );
  expect(screen.getByText("Bambu Lab X1 Carbon")).toBeTruthy();
  expect(screen.getByText("private.gcode")).toBeTruthy();
  expect(screen.getByText("Chamber 33°C")).toBeTruthy();
  expect(screen.queryByRole("progressbar")).toBeNull();
  expect(screen.queryByText(/Prism3D|Camera picture|Atlas|Printing|%|left|Layer|Nozzle|Bed/)).toBeNull();
});

test("zero readings are present; absent readings and blank labels leave no placeholders", () => {
  const options = { ...defaultOverlay, logo: false };
  const { rerender } = render(<OverlayGraphics options={options} data={{ progress: 0, layer: 0, left: 0, bed: 0 }} />);
  expect(screen.getByRole("progressbar", { value: { now: 0 } })).toBeTruthy();
  expect(screen.getByText("0%")).toBeTruthy();
  expect(screen.getByText("Layer 0")).toBeTruthy();
  expect(screen.getByText("0 min left")).toBeTruthy();
  expect(screen.getByText("Bed 0°C")).toBeTruthy();
  rerender(<OverlayGraphics options={options} data={{ name: " ", status: "", total_layers: 42 }} />);
  expect(screen.queryByRole("progressbar")).toBeNull();
  expect(screen.queryByText(/\S/)).toBeNull();
});
