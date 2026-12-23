import { type Pose, renderFrame } from "./frame";
import { PreviewProblem } from "./limits";

export { previewResource } from "./read-preview";

export function draw(canvas: HTMLCanvasElement, mesh: Float32Array, pose: Pose) {
  const { width, height } = canvas;
  const context = canvas.getContext("2d");
  if (!context) return "This browser cannot draw a 3D preview.";
  try {
    const pixels = renderFrame(mesh, pose, width, height);
    context.putImageData(new ImageData(pixels, width, height), 0, 0);
    context.globalCompositeOperation = "source-in";
    context.fillStyle = getComputedStyle(canvas).color;
    context.fillRect(0, 0, width, height);
    return "";
  } catch (problem) {
    context.clearRect(0, 0, width, height);
    return problem instanceof PreviewProblem ? problem.message : "Could not draw the model.";
  }
}
