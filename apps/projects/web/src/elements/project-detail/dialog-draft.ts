import type { ProjectModel } from "../../project-files/file-api";
import { type RevisionTarget, revisionLabel } from "./history";

export type Draft =
  | { kind: "name"; model?: ProjectModel | undefined; value: string }
  | { kind: "inputs"; target: RevisionTarget }
  | { kind: "move" }
  | { kind: "trace"; target: RevisionTarget; selected: string }
  | { kind: "preview"; target: RevisionTarget };

export function draftTitle(draft: Draft) {
  switch (draft.kind) {
    case "name":
      return draft.model ? "Rename model" : "New model";
    case "inputs":
      return "Record inputs";
    case "move":
      return "Move project?";
    case "trace":
      return "Revision lineage";
    case "preview":
      return `Preview ${revisionLabel(draft.target)}`;
    default: {
      const exhaustive: never = draft;
      return exhaustive;
    }
  }
}
