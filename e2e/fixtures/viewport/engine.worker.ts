import type { Snapshot, WorkerCommand, WorkerSignal } from "./contract";
import { paint, project } from "./paint";

const send = (signal: WorkerSignal) => self.postMessage(signal);
let model: Snapshot = { turns: 0, busy: false, workMs: 0 };
let target: { surface: number; context: OffscreenCanvasRenderingContext2D | null } | undefined;

function draw() {
  if (!target) return;
  const points = project(model.turns);
  if (target.context) paint(target.context, points);
  else send({ kind: "frame", surface: target.surface, points });
}

function publish(next: Snapshot) {
  model = next;
  send({ kind: "snapshot", snapshot: model });
}

// Busy-spin for a fixed wall-time budget in cooperative chunks.
// The worker gets a chance to process a command between chunks.
function work() {
  if (model.busy) return;
  publish({ ...model, busy: true, workMs: 0 });
  let slices = 0;
  let workMs = 0;
  const step = () => {
    const start = performance.now();
    let now = start;
    while (now - start < 10) now = performance.now();
    workMs += now - start;
    if (++slices < 100) setTimeout(step, 0);
    else publish({ ...model, busy: false, workMs });
  };
  step();
}

self.addEventListener("message", ({ data }: MessageEvent<WorkerCommand>) => {
  switch (data.kind) {
    case "attach": {
      const context = data.canvas?.getContext("2d") ?? null;
      if (data.canvas && !context) {
        send({ kind: "failed" });
        return;
      }
      target = { surface: data.surface, context };
      draw();
      break;
    }
    case "detach":
      if (target?.surface === data.surface) target = undefined;
      break;
    case "turn":
      publish({ ...model, turns: model.turns + 1 });
      draw();
      break;
    case "work":
      work();
      break;
  }
});

publish(model);
