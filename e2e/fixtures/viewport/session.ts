import type { EnginePort, State, WorkerCommand, WorkerSignal } from "./contract";
import { paint } from "./paint";

function transfer(canvas: HTMLCanvasElement) {
  if (typeof canvas.transferControlToOffscreen !== "function") return null;
  try {
    return canvas.transferControlToOffscreen();
  } catch {
    return null;
  }
}

/** One local session; the worker is the only writer. Subscribers see a replay of the last signal. */
export function openEngine() {
  let worker: Worker | undefined;
  let state: State = { status: "loading" };
  let surface = 0;
  let fallback: CanvasRenderingContext2D | null = null;
  const listeners = new Set<(state: State) => void>();

  function publish(next: State) {
    state = next;
    for (const listener of listeners) listener(next);
  }

  function fail() {
    worker?.terminate();
    worker = undefined;
    publish({ status: "failed" });
  }

  function post(message: WorkerCommand, transfers: Transferable[] = []) {
    try {
      worker?.postMessage(message, transfers);
    } catch {
      fail();
    }
  }

  try {
    worker = new Worker(new URL("./engine.worker.ts", import.meta.url), { type: "module" });
    worker.addEventListener("error", fail);
    worker.addEventListener("messageerror", fail);
    worker.addEventListener("message", ({ data }: MessageEvent<WorkerSignal>) => {
      if (!worker) return;
      switch (data.kind) {
        case "snapshot":
          publish({ status: "ready", snapshot: data.snapshot });
          break;
        case "frame":
          if (data.surface === surface && fallback) paint(fallback, data.points);
          break;
        case "failed":
          fail();
          break;
      }
    });
  } catch {
    fail();
  }

  const port: EnginePort = {
    send: (kind) => post({ kind }),
    subscribe(listener) {
      listeners.add(listener);
      listener(state);
      return () => listeners.delete(listener);
    },
    attach(canvas) {
      if (!worker) return () => {};
      const id = ++surface;
      const offscreen = transfer(canvas);
      canvas.dataset["renderer"] = offscreen ? "worker" : "fallback";
      fallback = offscreen ? null : canvas.getContext("2d");
      if (!offscreen && !fallback) fail();
      else post({ kind: "attach", surface: id, canvas: offscreen }, offscreen ? [offscreen] : []);
      return () => {
        if (id === surface) {
          surface++;
          fallback = null;
          post({ kind: "detach", surface: id });
        }
      };
    },
  };
  return {
    port,
    close() {
      worker?.terminate();
      worker = undefined;
      fallback = null;
      listeners.clear();
    },
  };
}
