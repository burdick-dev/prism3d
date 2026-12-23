import type { Printer, PrinterModel, Slot, Toolhead } from "./printers";

export function record(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

export function text(value: unknown): value is string {
  return typeof value === "string";
}

export function number(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

const boolean = (value: unknown) => typeof value === "boolean";
const nullable = (value: unknown, test: (input: unknown) => boolean) => value === null || test(value);
const optional = (value: unknown, test: (input: unknown) => boolean) => value === undefined || test(value);
const listOf = (value: unknown, test: (input: unknown) => boolean) => Array.isArray(value) && value.every(test);

export function isPrinterModel(value: unknown): value is PrinterModel {
  if (!record(value)) return false;
  const { id, name, description, protocol, drawing, brand } = value;
  return (
    [id, name, description, protocol].every(text) &&
    ["toolchanger", "single", "enclosed", "open-frame", "open-toolchanger"].some((kind) => kind === drawing) &&
    optional(brand, (item) => nullable(item, text))
  );
}

function isToolhead(value: unknown): value is Toolhead {
  if (!record(value)) return false;
  const { label, temperature, target, active, nozzle } = value;
  return (
    text(label) &&
    nullable(temperature, number) &&
    nullable(target, number) &&
    boolean(active) &&
    optional(nozzle, isNozzleInfo)
  );
}

function isNozzleInfo(value: unknown) {
  if (!record(value)) return false;
  const { diameter, material, flow, wear, max_temp, serial, filament, filament_id, filament_color } = value;
  return (
    [diameter, wear, max_temp].every((item) => nullable(item, number)) &&
    [material, flow, serial, filament, filament_id, filament_color].every((item) => nullable(item, text))
  );
}

function isFilament(value: unknown) {
  if (!record(value)) return false;
  const { name, color_name, id, nozzle_min, nozzle_max, k, brand, bed_min, bed_max, density, cataloged } = value;
  return (
    [name, color_name, id].every((item) => nullable(item, text)) &&
    [nozzle_min, nozzle_max, k].every((item) => nullable(item, number)) &&
    optional(brand, (item) => nullable(item, text)) &&
    [bed_min, bed_max, density].every((item) => optional(item, (entry) => nullable(entry, number))) &&
    optional(cataloged, boolean)
  );
}

function isSlot(value: unknown): value is Slot {
  if (!record(value)) return false;
  const { index, loaded, material, color, unit, remaining, filament, tag, external, unreported, holder } = value;
  return (
    number(index) &&
    boolean(loaded) &&
    nullable(material, text) &&
    nullable(color, text) &&
    [unit, remaining].every((item) => optional(item, number)) &&
    [external, unreported].every((item) => optional(item, boolean)) &&
    optional(filament, isFilament) &&
    optional(tag, (item) => record(item) && text(item["kind"]) && text(item["value"])) &&
    optional(holder, text)
  );
}

function isCamera(value: unknown) {
  if (!record(value)) return false;
  const { kind, shown, revision, still_revision, orientation, buddy, mjpeg_fallback } = value;
  return (
    ["rtsp", "mjpeg", "webrtc", "usb", "snapshot", "unsupported"].some((item) => item === kind) &&
    text(shown) &&
    [revision, still_revision].every((item) => optional(item, text)) &&
    optional(orientation, isOrientation) &&
    optional(buddy, (item) => record(item) && text(item["printerId"]) && text(item["cameraId"])) &&
    optional(mjpeg_fallback, boolean)
  );
}

function isOrientation(value: unknown) {
  if (!record(value)) return false;
  const { rotation, flip_horizontal, flip_vertical, aspect_ratio, revision } = value;
  return (
    [0, 90, 180, 270].some((angle) => rotation === angle) &&
    boolean(flip_horizontal) &&
    boolean(flip_vertical) &&
    nullable(aspect_ratio, text) &&
    optional(revision, text)
  );
}

function hasReadings(value: Record<string, unknown>) {
  const {
    status,
    job_state,
    job_name,
    job_progress,
    nozzle_temp,
    bed_temp,
    chamber_temp,
    print_duration,
    remaining_seconds,
    settable,
    light_on,
    details,
    errors,
    plate_cleared,
  } = value;
  return (
    [status, job_state, job_name].every((item) => nullable(item, text)) &&
    [job_progress, nozzle_temp, bed_temp, chamber_temp, print_duration, remaining_seconds].every((item) =>
      nullable(item, number),
    ) &&
    nullable(light_on, boolean) &&
    optional(plate_cleared, boolean) &&
    optional(details, isDetails) &&
    optional(errors, (item) => listOf(item, record)) &&
    optional(settable, (item) => listOf(item, text))
  );
}

function isDetails(value: unknown) {
  if (!record(value)) return false;
  const { preparing, layer, total_layers, fans, nozzles, units } = value;
  return (
    optional(preparing, (item) => nullable(item, text)) &&
    [layer, total_layers].every((item) => optional(item, (entry) => nullable(entry, number))) &&
    [fans, nozzles, units].every((items) => listOf(items, record))
  );
}

export function isPrinter(value: unknown): value is Printer {
  if (!record(value)) return false;
  const {
    id,
    model,
    name,
    address,
    toolheads,
    slots,
    has_token,
    camera,
    camera_choices,
    camera_config,
    overlay_revision,
  } = value;
  return (
    text(id) &&
    id.length > 0 &&
    text(name) &&
    text(address) &&
    isPrinterModel(model) &&
    listOf(toolheads, isToolhead) &&
    nullable(slots, (item) => listOf(item, isSlot)) &&
    boolean(has_token) &&
    optional(camera, (item) => nullable(item, isCamera)) &&
    optional(camera_choices, record) &&
    optional(camera_config, record) &&
    optional(overlay_revision, (item) => listOf(item, text)) &&
    hasReadings(value)
  );
}

export function eventValue({ data }: MessageEvent<unknown>): unknown {
  if (typeof data !== "string") return undefined;
  try {
    return JSON.parse(data);
  } catch {
    return undefined;
  }
}
