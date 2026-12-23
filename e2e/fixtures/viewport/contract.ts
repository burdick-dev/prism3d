export const width = 240;
export const height = 160;

export type Command = "turn" | "work";
export type Snapshot = Readonly<{ turns: number; busy: boolean; workMs: number }>;
export type State = { status: "loading" | "failed" } | { status: "ready"; snapshot: Snapshot };
export type Point = readonly [number, number];

export type WorkerCommand =
  | { kind: Command }
  | { kind: "attach"; surface: number; canvas: OffscreenCanvas | null }
  | { kind: "detach"; surface: number };
export type WorkerSignal =
  | { kind: "snapshot"; snapshot: Snapshot }
  | { kind: "frame"; surface: number; points: readonly Point[] }
  | { kind: "failed" };

/** The fixture composition lends this port to both elements; it owns disposal. */
export interface EnginePort {
  send(command: Command): void;
  subscribe(listener: (state: State) => void): () => void;
  attach(canvas: HTMLCanvasElement): () => void;
}
