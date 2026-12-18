import { type KeyboardEvent, type PointerEvent, useEffect, useId, useRef, useState } from "react";
import { Banner, Button } from "../../ui";
import { type Pose, renderFrame } from "./frame";
import { PreviewProblem } from "./limits";

const initial = { turn: 30, tilt: 30 };
const steps = [
  { name: "Rotate left", key: "ArrowLeft", turn: -15, tilt: 0 },
  { name: "Rotate right", key: "ArrowRight", turn: 15, tilt: 0 },
  { name: "Rotate up", key: "ArrowUp", turn: 0, tilt: 15 },
  { name: "Rotate down", key: "ArrowDown", turn: 0, tilt: -15 },
];

function useRotation() {
  const [pose, setPose] = useState(initial);
  const drag = useRef<{ pointer: number; x: number; y: number } | null>(null);
  function rotate(step: Pose) {
    setPose(({ turn, tilt }) => ({ turn: (turn + step.turn) % 360, tilt: (tilt + step.tilt) % 360 }));
  }
  function onKeyDown(event: KeyboardEvent) {
    const step = steps.find(({ key }) => event.key === key);
    if (!step) return;
    event.preventDefault();
    rotate(step);
  }
  function onPointerDown(event: PointerEvent<HTMLCanvasElement>) {
    if (drag.current || event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { pointer: event.pointerId, x: event.clientX, y: event.clientY };
  }
  function onPointerMove(event: PointerEvent) {
    const last = drag.current;
    if (!last || last.pointer !== event.pointerId) return;
    rotate({ turn: (event.clientX - last.x) / 2, tilt: (last.y - event.clientY) / 2 });
    last.x = event.clientX;
    last.y = event.clientY;
  }
  function end(event: PointerEvent) {
    if (drag.current?.pointer === event.pointerId) drag.current = null;
  }
  return {
    pose,
    rotate,
    reset: () => setPose(initial),
    handlers: {
      onKeyDown,
      onPointerDown,
      onPointerMove,
      onPointerUp: end,
      onPointerCancel: end,
      onLostPointerCapture: end,
    },
  };
}

function draw(canvas: HTMLCanvasElement, mesh: Float32Array, pose: Pose) {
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

function useDrawing(mesh: Float32Array, pose: Pose) {
  const ref = useRef<HTMLCanvasElement>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    const canvas = ref.current;
    if (!canvas) return;
    const frame = requestAnimationFrame(() => setError(draw(canvas, mesh, pose)));
    return () => cancelAnimationFrame(frame);
  }, [mesh, pose]);
  return { ref, error };
}

export function MeshView({ mesh, name }: { mesh: Float32Array; name: string }) {
  const { pose, handlers, rotate, reset } = useRotation();
  const { ref, error } = useDrawing(mesh, pose);
  const count = mesh.length / 9;
  const hint = useId();
  return (
    <>
      <div className="preview-facts">
        <strong>{count === 1 ? "1 triangle" : `${count} triangles`}</strong>
        <span>{`Turn ${Math.round(pose.turn)}° · Tilt ${Math.round(pose.tilt)}°`}</span>
      </div>
      <canvas
        ref={ref}
        width={640}
        height={480}
        role="img"
        tabIndex={0}
        aria-label={`3D preview of ${name}`}
        aria-describedby={hint}
        {...handlers}
      />
      {error && <Banner>{error}</Banner>}
      <p id={hint}>Drag the model or use the arrow keys to rotate.</p>
      <div className="project-chips">
        {steps.map((step) => (
          <Button type="button" className="project-chip" key={step.key} onClick={() => rotate(step)}>
            {step.name}
          </Button>
        ))}
        <Button type="button" className="project-chip" onClick={reset}>
          Reset view
        </Button>
      </div>
    </>
  );
}
