import { createContext, type ReactNode, useContext, useEffect, useMemo } from "react";
import {
  type Derivation,
  type FileRevision,
  type ProjectFile,
  type ProjectModel,
  revisionChoices,
} from "../data/file-api";
import "./lineage.css";

type Props = { files: ProjectFile[]; models: ProjectModel[] };

function indexLineage({ files, models }: Props) {
  const choices = revisionChoices({ files, models });
  const labels = new Map(choices.map(({ id, label }) => [id, label]));
  const uses = new Map<string, string[]>();
  for (const { revisions } of files) {
    for (const revision of revisions) indexUses(uses, revision);
  }
  return { labels, uses };
}

function indexUses(uses: Map<string, string[]>, revision: FileRevision) {
  // A parent is another save of the same file, not a recorded input.
  for (const source of revision.derivation?.revision_ids ?? []) {
    const outputs = uses.get(source) ?? [];
    outputs.push(revision.id);
    uses.set(source, outputs);
  }
}

const Context = createContext<ReturnType<typeof indexLineage> | null>(null);

export function LineageProvider({ files, models, children }: Props & { children: ReactNode }) {
  const index = useMemo(() => indexLineage({ files, models }), [files, models]);
  useEffect(() => {
    // A copied fragment can arrive before the asynchronous history has mounted.
    const fragment = window.location.hash.slice(1);
    if (fragment.startsWith("revision-")) document.getElementById(fragment)?.focus();
  }, []);
  return <Context.Provider value={index}>{children}</Context.Provider>;
}

export function useLineage() {
  return useContext(Context);
}

export function Lineage({ revision }: { revision: FileRevision }) {
  const index = useLineage();
  if (!index) return null;
  const { derivation } = revision;
  const outputs = index.uses.get(revision.id);
  if (!derivation && !outputs) return null;
  return (
    <div className="revision-lineage">
      <RevisionLinks label="Made from" ids={derivation?.revision_ids} labels={index.labels} />
      <Process derivation={derivation} />
      <RevisionLinks label="Used in" ids={outputs} labels={index.labels} />
    </div>
  );
}

function RevisionLinks({ label, ids, labels }: { label: string; ids?: string[]; labels: Map<string, string> }) {
  if (!ids?.length) return null;
  return (
    <fieldset className="revision-links" aria-label={label}>
      <span className="project-label">{label}</span>
      <div>
        {ids.map((id) => (
          <a key={id} className="library-text-link" href={`#revision-${id}`}>
            {labels.get(id) ?? id}
          </a>
        ))}
      </div>
    </fieldset>
  );
}

function Process({ derivation }: { derivation: Derivation | null }) {
  const { tool, settings } = derivation ?? {};
  if (!tool && !settings) return null;
  return (
    <dl>
      <ProcessDetail label="Tool" value={tool} />
      <ProcessDetail label="Settings" value={settings} />
    </dl>
  );
}

function ProcessDetail({ label, value }: { label: string; value?: string | null }) {
  if (!value) return null;
  return (
    <>
      <dt className="project-label">{label}</dt>
      <dd>{value}</dd>
    </>
  );
}
