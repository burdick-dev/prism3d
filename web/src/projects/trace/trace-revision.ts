import { type Derivation, type ProjectHistory, revisionChoices } from "../data/file-api";

export type Step = { id: string; label: string; derivation: Derivation | null; unavailable?: boolean };
export type Input = Step & { distance: number; usedIn: string[] };

export function traceRevision(history: ProjectHistory, id: string) {
  const revisions = new Map(revisionChoices(history).map((revision) => [revision.id, revision]));
  const current = revisions.get(id);
  if (!current) return;
  const file = history.files.find((file) => file.id === current.fileId);
  const parent = file?.revisions.find((revision) => revision.id === id)?.parent_revision_id;
  const outputs = [...revisions.values()].filter((step) => step.derivation?.revision_ids.includes(id));
  return {
    current,
    editParent: parent && revisions.get(parent)?.label,
    inputs: inputChain(current, revisions),
    outputs,
  };
}

function inputChain(current: Step, revisions: Map<string, Step>) {
  // Insertion order gives nearest inputs first. Visit each revision only once,
  // but retain every edge when several steps share the same input.
  const queue = new Map<string, Input>([[current.id, { ...current, distance: 0, usedIn: [] }]]);
  for (const step of queue.values()) {
    for (const source of step.derivation?.revision_ids ?? []) {
      const entry = queue.get(source) ?? inputAt(revisions, source, step.distance + 1);
      entry.usedIn.push(step.label);
      queue.set(source, entry);
    }
  }
  queue.delete(current.id);
  return [...queue.values()];
}

function inputAt(revisions: Map<string, Step>, id: string, distance: number): Input {
  const step = revisions.get(id) ?? {
    id,
    label: `Unavailable input: ${id}`,
    derivation: null,
    unavailable: true,
  };
  return { ...step, distance, usedIn: [] };
}
