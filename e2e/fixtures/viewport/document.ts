import { elementLoader } from "../../../shared/web/src/element-loader";
import type { installRuntime } from "../../../shared/web/src/runtime";
import type { Command, EnginePort } from "./contract";
import { openEngine } from "./session";

type Placements = ReturnType<typeof import("../../../host/web/release-document").releaseDocument>["placements"];

function command(port: EnginePort, kind: Command, label: string) {
  const button = document.createElement("button");
  button.type = "button";
  button.textContent = label;
  button.addEventListener("click", () => port.send(kind));
  return button;
}

function tools(port: EnginePort) {
  const group = document.createElement("div");
  const turn = command(port, "turn", "Rotate model");
  const work = command(port, "work", "Start synthetic work");
  const detail = document.createElement("output");
  detail.setAttribute("aria-label", "Inspector state");
  const stop = port.subscribe((state) => {
    turn.disabled = state.status !== "ready";
    work.disabled = state.status !== "ready" || state.snapshot.busy;
    detail.dataset["turn"] = state.status === "ready" ? String(state.snapshot.turns) : "";
    detail.dataset["workMs"] = state.status === "ready" ? String(state.snapshot.workMs) : "";
    detail.value = state.status === "ready" ? `Turns: ${state.snapshot.turns}` : "No model";
  });
  group.append(turn, work, detail);
  return { group, stop };
}

export async function mountFixture(install: typeof installRuntime, placements: Placements, layout: string) {
  const load = elementLoader();
  const runtime = install(document, {
    installed: placements.installed,
    placeElement: (owner, tag) => {
      const publication = placements.elements.find((entry) => entry.owner === owner && entry.tag === tag);
      if (!publication) return Promise.reject(new Error(`No publication for ${tag}`));
      return load(publication);
    },
  });
  const [page, viewport] = await Promise.all([
    runtime.place(layout, `${layout}-layout`),
    runtime.place("proof", "proof-viewport"),
  ]);
  const engine = openEngine();
  const inspector = tools(engine.port);
  Object.assign(viewport, { engine: engine.port });
  Object.assign(page, { viewport, tools: inspector.group });
  document.body.append(page);
  // A fixture session lives for its document (including a cached history entry).
  window.addEventListener("pagehide", ({ persisted }) => {
    if (persisted) return;
    inspector.stop();
    engine.close();
  });
}
