export type PrinterId = string;
export type ClipId = string;
export type Revision = string;
export type RecordingId = string;
export type RenderId = string;
export type Seconds = number;
export type Mode = "off" | "layers" | "bambu";

export interface Printer {
  readonly id: PrinterId;
  readonly name: string;
  readonly bambu: boolean;
  readonly mode: Mode;
}

export interface Setting {
  readonly id: PrinterId;
  readonly mode: Mode;
  readonly expected: Mode;
}

interface Choice {
  readonly id: RecordingId;
  readonly name: string;
}

export interface Render {
  readonly id: RenderId;
  readonly progress: number;
  readonly state: "queued" | "running" | "failed";
  readonly error: string | null;
}

interface ClipRecord {
  readonly id: ClipId;
  readonly revision: Revision;
  readonly incomplete: boolean;
  readonly printer_id: PrinterId;
  readonly printer_name: string;
  readonly name: string;
  readonly kind: "bambu" | "layers" | "edited";
  readonly created_at: Seconds;
  readonly layers: number | null;
  readonly duration: Seconds | null;
  readonly error: string | null;
  readonly choices: readonly Choice[];
  readonly render: Render | null;
}

export type PendingClip = ClipRecord & { readonly state: "capturing" | "processing" | "review" | "failed" };
export type Clip = PendingClip | (ClipRecord & { readonly state: "ready" });

export interface Library {
  readonly printers: readonly Printer[];
  readonly clips: readonly Clip[];
}

function object(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function finite(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

function optionalText(value: unknown) {
  return value === null || typeof value === "string";
}

function choice(value: unknown): value is Choice {
  return object(value) && typeof value["id"] === "string" && typeof value["name"] === "string";
}

export function isMode(value: unknown): value is Mode {
  return value === "off" || value === "layers" || value === "bambu";
}

function printer(value: unknown): value is Printer {
  return choice(value) && "bambu" in value && typeof value.bambu === "boolean" && "mode" in value && isMode(value.mode);
}

function render(value: unknown): value is Render {
  if (!object(value)) return false;
  const { id, progress, state, error } = value;
  return (
    typeof id === "string" &&
    finite(progress) &&
    progress >= 0 &&
    progress <= 100 &&
    (state === "queued" || state === "running" || state === "failed") &&
    optionalText(error)
  );
}

function clip(value: unknown): value is Clip {
  if (!object(value)) return false;
  const { name, kind, incomplete, created_at, layers, duration, error, state, choices } = value;
  return (
    ["id", "revision", "printer_id", "printer_name"].every((field) => typeof value[field] === "string") &&
    typeof name === "string" &&
    (kind === "bambu" || kind === "layers" || kind === "edited") &&
    typeof incomplete === "boolean" &&
    finite(created_at) &&
    (layers === null || finite(layers)) &&
    (duration === null || (finite(duration) && duration >= 0)) &&
    optionalText(error) &&
    (state === "capturing" ||
      state === "processing" ||
      state === "review" ||
      state === "ready" ||
      state === "failed") &&
    Array.isArray(choices) &&
    choices.every(choice) &&
    (value["render"] === null || render(value["render"]))
  );
}

export function isLibrary(value: unknown): value is Library {
  return (
    object(value) &&
    Array.isArray(value["printers"]) &&
    value["printers"].every(printer) &&
    Array.isArray(value["clips"]) &&
    value["clips"].every(clip)
  );
}

export const source = { bambu: "Bambu native", layers: "Layer capture", edited: "Edited" };
export const recorded = (clip: Clip) => new Date(clip.created_at * 1000).toLocaleString();
export const seconds = (duration: Seconds) => `${Number(duration.toFixed(3))} s`;

export function activeRender(clip: Clip) {
  const job = clip.render;
  return job?.state === "queued" || job?.state === "running" ? job : undefined;
}

export function activeLibrary(library: Library | undefined) {
  return library?.clips.some((clip) => clip.state === "capturing" || clip.state === "processing" || activeRender(clip));
}
