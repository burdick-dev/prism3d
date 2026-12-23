import { type Pose, renderFrame } from "./frame";
import { PreviewProblem } from "./limits";

export { previewResource } from "./read-preview";

type PaintContext = Pick<
  CanvasRenderingContext2D,
  "putImageData" | "globalCompositeOperation" | "fillStyle" | "fillRect" | "clearRect"
>;

export function draw(
  canvas: HTMLCanvasElement,
  mesh: Float32Array,
  pose: Pose,
  context: PaintContext | null = canvas.getContext("2d"),
) {
  const { width, height } = canvas;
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
