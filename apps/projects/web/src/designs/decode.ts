import { storedWebUrl } from "../screen/web-url";
import { type Design, type DesignDetails, type LibraryTarget, priorities, stages, statuses } from "./model";

export function record(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

export function nonempty(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

function knownOption(options: object, value: unknown) {
  return nonempty(value) && Object.hasOwn(options, value);
}

function optionalSource(value: unknown) {
  return value === null || (nonempty(value) && storedWebUrl(value) !== null);
}

function validDetails(value: unknown): value is DesignDetails {
  if (!record(value)) return false;
  const { title, notes, printer_type, material, source_url, stage, priority } = value;
  return (
    nonempty(title) &&
    [notes, printer_type, material].every((text) => text === null || typeof text === "string") &&
    optionalSource(source_url) &&
    knownOption(stages, stage) &&
    knownOption(priorities, priority)
  );
}

function validLibraryTarget(value: Record<string, unknown>): value is LibraryTarget {
  if (!nonempty(value["project_id"])) return false;
  const keys = Object.keys(value).filter((key) => key !== "project_id");
  return (
    keys.length <= 1 &&
    keys.every((key) => ["model_id", "revision_id", "snapshot_id"].includes(key) && nonempty(value[key]))
  );
}

function validTarget(value: unknown): value is Design["target"] {
  if (value === null) return true;
  if (!record(value)) return false;
  if (value["unavailable"] === true) return Object.keys(value).length === 1;
  return validLibraryTarget(value);
}

export function validDesign(value: unknown): value is Design {
  if (!record(value)) return false;
  return (
    nonempty(value["id"]) &&
    knownOption(statuses, value["status"]) &&
    validDetails(value["details"]) &&
    validTarget(value["target"])
  );
}
