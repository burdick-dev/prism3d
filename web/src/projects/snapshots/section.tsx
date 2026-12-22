import { lazy, Suspense, useId, useState } from "react";
import { clearFragment } from "../browser/fragment";
import type { ProjectHistory } from "../data/file-api";
import type { Project } from "../data/library-api";

const Snapshots = lazy(() => import("./panel").then(({ Snapshots }) => ({ default: Snapshots })));

type Props = { project: Project; history?: ProjectHistory | undefined; requested?: string | undefined };

export function SnapshotSection({ project, history, requested }: Props) {
  if (!history || !Number.isSafeInteger(history.generation)) return null;
  return <Toggle project={project} history={history} requested={requested} />;
}

function Toggle({ project, history, requested }: Props & { history: ProjectHistory }) {
  // null is closed, "" is the list without a selection.
  const [manual, setManual] = useState<string | null>(null);
  const id = useId();
  const selected = requested ?? manual;
  const open = selected !== null;

  function select(value: string | null) {
    clearFragment("snapshot");
    setManual(value);
  }

  return (
    <div>
      <button
        type="button"
        className="project-chip"
        aria-expanded={open}
        aria-controls={id}
        onClick={() => select(open ? null : "")}
      >
        Snapshots
      </button>
      <section id={id} aria-label="Snapshots" hidden={!open}>
        {open && (
          <Suspense fallback={<p role="status">Loading snapshots…</p>}>
            <Snapshots project={project} history={history} selected={selected} select={select} />
          </Suspense>
        )}
      </section>
    </div>
  );
}
