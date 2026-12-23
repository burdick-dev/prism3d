import { newId } from "../screen/id";
import { DesignError } from "./api";
import {
  type Design,
  type DesignCreation,
  type DesignDetails,
  type DesignQueue,
  type DesignWrite,
  type LibraryTarget,
  linkedTarget,
  priorities,
  stages,
} from "./model";
import type { Screen } from "./navigation";
import type { ReadNeeds } from "./reads";
import type { ReferenceKind } from "./references";

export type WriteState =
  | { status: "idle" }
  | { status: "saving" }
  | { status: "failed"; error: Error; creation: DesignCreation | undefined };

export type PickerState =
  | { kind: "projects"; projectId: string; choice?: ReferenceKind }
  | { kind: "preview"; target: LibraryTarget };

export class Editor {
  readonly revision: DesignQueue["revision"];
  readonly original: DesignDetails | undefined;
  reviewed: DesignDetails | undefined;
  draft: DesignDetails | undefined;
  position: number;
  picker: PickerState;
  write: WriteState = { status: "idle" };

  constructor(
    readonly screen: Screen,
    queue: DesignQueue,
  ) {
    const item = itemOnScreen(screen, queue);
    this.revision = queue.revision;
    this.original = this.reviewed = item?.details;
    this.position = item ? activeItems(queue).indexOf(item) : 0;
    const projectId = (screen.kind === "pick" ? screen.projectId : linkedTarget(item)?.project_id) ?? "";
    this.picker = { kind: "projects", projectId };
  }

  get pendingCreation() {
    return this.write.status === "failed" ? this.write.creation : undefined;
  }

  get errorStatus() {
    return this.write.status === "failed" && this.write.error instanceof DesignError ? this.write.error.status : 0;
  }

  refuse(error: Error, change: DesignWrite) {
    const rejected = error instanceof DesignError && [413, 422].includes(error.status);
    this.write = { status: "failed", error, creation: !rejected && "requestId" in change ? change : undefined };
  }

  stale(queue: DesignQueue) {
    if (this.screen.kind === "edit") return [404, 412].includes(this.errorStatus);
    if ([404, 409, 412].includes(this.errorStatus)) return true;
    const hasRevision = ["order", "set_aside", "complete", "remove", "relink"].includes(this.screen.kind);
    return hasRevision && this.revision !== queue.revision && this.write.status !== "saving";
  }

  conflict(item?: Design) {
    return !!(this.reviewed && item && Object.keys(changes(this.reviewed, item.details)).length);
  }

  submission(form: HTMLFormElement, item?: Design, target?: LibraryTarget): DesignWrite {
    if (this.pendingCreation) return this.pendingCreation;
    const details = readDesign(form);
    if (item && this.original) return { action: "edit", id: item.id, details: changes(this.original, details) };
    return { requestId: newId(), details, ...(target ? { target } : {}) };
  }
}

export function itemOnScreen(screen: Screen, queue: DesignQueue) {
  return "id" in screen ? queue.items.find(({ id }) => id === screen.id) : undefined;
}

export function activeItems(queue: DesignQueue) {
  return queue.items.filter((item) => item.status === "active");
}

export function readNeeds(editor: Editor, queue: DesignQueue): ReadNeeds {
  if (editor.stale(queue)) return {};
  const { screen, picker } = editor;
  if (screen.kind === "list") return { library: queue.items.length === 0 };
  if (screen.kind === "detail" || screen.kind === "linked")
    return { target: linkedTarget(itemOnScreen(screen, queue)) };
  if (screen.kind !== "pick" && screen.kind !== "relink") return {};
  if (picker.kind === "preview") return { target: picker.target };
  const choices = picker.choice ? { projectId: picker.projectId, kind: picker.choice } : undefined;
  return { library: true, choices };
}

function changes(original: DesignDetails, draft: DesignDetails): Partial<DesignDetails> {
  const result: Partial<DesignDetails> = {};
  function compare<Key extends keyof DesignDetails>(key: Key) {
    if (original[key] !== draft[key]) result[key] = draft[key];
  }
  compare("title");
  compare("notes");
  compare("source_url");
  compare("stage");
  compare("priority");
  compare("printer_type");
  compare("material");
  return result;
}

export function readDesign(form: HTMLFormElement): DesignDetails {
  const fields = new FormData(form);
  const value = (key: string) => String(fields.get(key) ?? "");
  const optional = (key: string) => value(key).trim() || null;
  return {
    title: value("title").trim(),
    notes: optional("notes"),
    source_url: optional("source_url"),
    stage: Object.keys(stages).find(isStage(value("stage"))) ?? "idea",
    priority: Object.keys(priorities).find(isPriority(value("priority"))) ?? "normal",
    printer_type: optional("printer_type"),
    material: optional("material"),
  };
}

function isStage(input: string) {
  return (key: string): key is DesignDetails["stage"] => key === input;
}

function isPriority(input: string) {
  return (key: string): key is DesignDetails["priority"] => key === input;
}

export function rememberDraft(event: Event, editor: Editor) {
  if (!(event.currentTarget instanceof HTMLFormElement)) return;
  const form = event.currentTarget;
  const draft = readDesign(form);
  const fields = new FormData(form);
  // Keep raw text while typing; only trim the submitted values.
  draft.title = String(fields.get("title") ?? "");
  draft.notes = String(fields.get("notes") ?? "");
  draft.source_url = String(fields.get("source_url") ?? "");
  draft.printer_type = String(fields.get("printer_type") ?? "");
  draft.material = String(fields.get("material") ?? "");
  editor.draft = draft;
}
