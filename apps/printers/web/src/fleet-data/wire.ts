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
const oneOf = (value: unknown, choices: readonly (string | number)[]) => choices.some((choice) => choice === value);
const nullable = (value: unknown, test: (input: unknown) => boolean) => value === null || test(value);
const optional = (value: unknown, test: (input: unknown) => boolean) => value === undefined || test(value);
const listOf = (value: unknown, test: (input: unknown) => boolean) => Array.isArray(value) && value.every(test);
const fields = (value: Record<string, unknown>, keys: readonly string[], test: (input: unknown) => boolean) =>
  keys.every((key) => test(value[key]));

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
    isCameraKind(kind) &&
    text(shown) &&
    [revision, still_revision].every((item) => optional(item, text)) &&
    optional(orientation, isOrientation) &&
    optional(buddy, (item) => record(item) && text(item["printerId"]) && text(item["cameraId"])) &&
    optional(mjpeg_fallback, boolean)
  );
}

function isCameraKind(value: unknown) {
  return oneOf(value, ["rtsp", "mjpeg", "webrtc", "usb", "snapshot", "unsupported"]);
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

function isCameraConfig(value: unknown) {
  if (!record(value)) return false;
  const { custom, kind, usb_id, snapshot, auto_snapshot } = value;
  return (
    boolean(custom) &&
    oneOf(kind, ["auto", "mjpeg", "snapshot"]) &&
    optional(usb_id, text) &&
    optional(snapshot, text) &&
    optional(auto_snapshot, boolean)
  );
}

function isCameraChoice(value: unknown) {
  if (!record(value)) return false;
  const { uid, name, service, enabled, kind, mjpeg_fallback } = value;
  return (
    [uid, name, service].every(text) &&
    boolean(enabled) &&
    nullable(kind, isCameraKind) &&
    optional(mjpeg_fallback, boolean)
  );
}

function isCameraChoices(value: unknown) {
  if (!record(value)) return false;
  const { revision, source, automatic, cameras } = value;
  return optional(revision, text) && text(source) && nullable(automatic, text) && listOf(cameras, isCameraChoice);
}

function isSlotPlace(value: unknown) {
  return record(value) && number(value["unit"]) && number(value["index"]);
}

function isError(value: unknown) {
  if (!record(value)) return false;
  const { message, category, level, place, title, detail, code, link, link_label, said, slot, unit, heater } = value;
  return (
    [message, category, title, detail].every(text) &&
    oneOf(level, ["info", "check", "act", "stop"]) &&
    oneOf(place, ["job", "slot", "unit", "heater", "camera", "door", "printer"]) &&
    [code, link, link_label, said, heater].every((item) => optional(item, text)) &&
    optional(slot, isSlotPlace) &&
    optional(unit, number)
  );
}

function hasReadings(value: Record<string, unknown>) {
  const numeric = ["job_progress", "nozzle_temp", "bed_temp", "chamber_temp", "print_duration", "remaining_seconds"];
  return (
    fields(value, ["status", "job_state", "job_name"], (item) => nullable(item, text)) &&
    fields(value, numeric, (item) => nullable(item, number)) &&
    nullable(value["light_on"], boolean) &&
    optional(value["plate_cleared"], boolean) &&
    optional(value["details"], isDetails) &&
    optional(value["errors"], (item) => listOf(item, isError)) &&
    optional(value["settable"], (item) => listOf(item, text))
  );
}

function isFan(value: unknown) {
  return record(value) && text(value["label"]) && number(value["percent"]) && optional(value["id"], text);
}

function isRackNozzle(value: unknown) {
  if (!record(value)) return false;
  const { label, diameter, color, active, status, info } = value;
  return (
    text(label) &&
    nullable(diameter, number) &&
    nullable(color, text) &&
    boolean(active) &&
    optional(status, text) &&
    optional(info, isNozzleInfo)
  );
}

function isUnit(value: unknown) {
  if (!record(value)) return false;
  const { name, id, humidity, temperature } = value;
  return text(name) && optional(id, number) && nullable(humidity, number) && nullable(temperature, number);
}

function isMotion(value: unknown) {
  if (!record(value)) return false;
  const { homed, can_extrude, extrude_from, steps } = value;
  return (
    text(homed) &&
    boolean(can_extrude) &&
    optional(extrude_from, (item) => nullable(item, number)) &&
    listOf(steps, number)
  );
}

function isAirDuct(value: unknown) {
  return record(value) && number(value["mode"]) && listOf(value["modes"], number);
}

function isDetails(value: unknown) {
  if (!record(value)) return false;
  const numeric = ["layer", "total_layers", "plate", "bed_target", "wifi_dbm"];
  return (
    optional(value["preparing"], (item) => nullable(item, text)) &&
    fields(value, numeric, (item) => optional(item, (entry) => nullable(entry, number))) &&
    optional(value["door_open"], (item) => nullable(item, boolean)) &&
    listOf(value["fans"], isFan) &&
    listOf(value["nozzles"], isRackNozzle) &&
    listOf(value["units"], isUnit) &&
    optional(value["motion"], (item) => nullable(item, isMotion)) &&
    optional(value["air_duct"], (item) => nullable(item, isAirDuct))
  );
}

export function isPrinter(value: unknown): value is Printer {
  if (!record(value)) return false;
  const { id, model, name, address, toolheads, slots } = value;
  return (
    text(id) &&
    id.length > 0 &&
    text(name) &&
    text(address) &&
    isPrinterModel(model) &&
    listOf(toolheads, isToolhead) &&
    nullable(slots, (item) => listOf(item, isSlot)) &&
    boolean(value["has_token"]) &&
    optional(value["camera"], (item) => nullable(item, isCamera)) &&
    optional(value["camera_choices"], isCameraChoices) &&
    optional(value["camera_config"], isCameraConfig) &&
    optional(value["overlay_revision"], (item) => listOf(item, text)) &&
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
