export const stages = {
  idea: "Idea",
  design: "Design",
  preparing: "Preparing",
  testing: "Testing",
  ready: "Ready",
} as const;

export const priorities = { low: "Low", normal: "Normal", high: "High" } as const;
export const statuses = { active: "Active", set_aside: "Set aside", completed: "Completed" } as const;

export type DesignId = string;
export type DesignScope = string;
export type DesignRevision = string;

export interface DesignDetails {
  title: string;
  notes: string | null;
  source_url: string | null;
  stage: keyof typeof stages;
  priority: keyof typeof priorities;
  printer_type: string | null;
  material: string | null;
}

export type LibraryTarget = { project_id: string } & (
  | { model_id?: never; revision_id?: never; snapshot_id?: never }
  | { model_id: string; revision_id?: never; snapshot_id?: never }
  | { model_id?: never; revision_id: string; snapshot_id?: never }
  | { model_id?: never; revision_id?: never; snapshot_id: string }
);

export interface Design {
  readonly id: DesignId;
  readonly status: keyof typeof statuses;
  readonly details: DesignDetails;
  readonly target: null | { readonly unavailable: true } | LibraryTarget;
}

export interface DesignQueue {
  readonly scope: DesignScope;
  readonly revision: DesignRevision;
  readonly items: readonly Design[];
}

export type DesignChange =
  | { action: "edit"; id: DesignId; details: Partial<DesignDetails> }
  | { action: "link"; id: DesignId; target: LibraryTarget | null }
  | { action: "move"; id: DesignId; before: DesignId | null }
  | { action: "set_aside" | "resume" | "complete" | "reopen" | "remove"; id: DesignId };

export interface DesignCreation {
  readonly requestId: string;
  readonly details: DesignDetails;
  readonly target?: LibraryTarget;
}

export type DesignWrite = DesignCreation | DesignChange;

export function linkedTarget(item?: Design): LibraryTarget | undefined {
  return item?.target && "project_id" in item.target ? item.target : undefined;
}
