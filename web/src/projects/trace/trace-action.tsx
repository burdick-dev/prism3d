import { useEffect, useId, useMemo, useRef, useState } from "react";
import { Banner } from "../../ui";
import type { FileRevision } from "../data/file-api";
import type { Project } from "../data/library-api";
import { useProjectFiles } from "../data/use-library";
import { useFileDialog } from "../library/file-dialogs";
import { LibraryReadFeedback } from "../library/parts";
import { type Input, type Step, traceRevision } from "./trace-revision";
import "../../confirm-dialog.css";
import "./trace.css";

type Target = { project: Project; revision: FileRevision; number: number };

export function TraceAction({ project, revision, number }: Target) {
  const open = useFileDialog();
  return (
    <button
      type="button"
      className="project-chip"
      aria-haspopup="dialog"
      aria-label={`Trace ${revision.file_name}, revision ${number}`}
      onClick={() =>
        open((dismiss) => <TraceDialog project={project} id={revision.id} dismiss={dismiss} />, revision.id)
      }
    >
      Trace
    </button>
  );
}

type DialogProps = { project: Project; id: string; dismiss: () => void };

function showRevision(id: string) {
  const fragment = `#revision-${id}`;
  // Assigning the existing hash does not fire a hashchange event.
  if (window.location.hash === fragment) window.dispatchEvent(new Event("hashchange"));
  else window.location.hash = fragment;
}

function TraceDialog({ project, id, dismiss }: DialogProps) {
  const title = useId();
  const ref = useRef<HTMLDialogElement>(null);
  const [selected, follow] = useState(id);
  const history = useProjectFiles(project, { refetchOnMount: false });
  const { data } = history;
  const trace = useMemo(() => data && traceRevision(data, selected), [data, selected]);
  useEffect(() => {
    const node = ref.current;
    node?.showModal();
    return () => node?.close();
  }, []);

  function close() {
    ref.current?.close();
    dismiss();
  }

  function openHistory() {
    close();
    showRevision(selected);
  }

  return (
    <dialog className="dialog trace-dialog" aria-labelledby={title} ref={ref} onCancel={close}>
      <div className="dialog-body">
        <div className="trace-heading">
          <h2 id={title}>Revision lineage</h2>
          <button type="button" className="project-chip" onClick={close}>
            Close
          </button>
        </div>
        <LibraryReadFeedback
          query={history}
          loading="Loading revision history…"
          failure="Could not load revision history."
          stale="Could not refresh revision history. Links may be out of date."
        />
        <TraceContent trace={trace} loaded={!!data} id={id} follow={follow} openHistory={openHistory} />
      </div>
    </dialog>
  );
}

type ContentProps = {
  trace: ReturnType<typeof traceRevision>;
  loaded: boolean;
  id: string;
  follow: Follow;
  openHistory: () => void;
};

function TraceContent({ trace, loaded, id, follow, openHistory }: ContentProps) {
  if (!loaded) return null;
  if (!trace) return <Banner code="revision_unavailable">This revision is unavailable.</Banner>;
  return (
    <>
      <div className="trace-selection">
        <Selection step={trace.current} parent={trace.editParent} />
        <div className="project-chips">
          <button type="button" className="project-open" onClick={openHistory}>
            Open in history
          </button>
          {trace.current.id !== id && (
            <button type="button" className="project-chip" onClick={() => follow(id)}>
              Back to start
            </button>
          )}
        </div>
      </div>
      <Steps title="Input chain" empty="No recorded inputs." steps={trace.inputs} follow={follow} />
      <Steps title="Direct outputs" empty="No recorded outputs." steps={trace.outputs} follow={follow} />
    </>
  );
}

function Selection({ step, parent }: { step: Step; parent?: string | null | undefined }) {
  const ref = useRef<HTMLHeadingElement>(null);
  const settings = step.derivation?.settings;
  useEffect(() => {
    ref.current?.focus();
  }, [step.id]);
  return (
    <>
      <h3 className="library-subtitle" ref={ref} tabIndex={-1}>
        {step.label}
      </h3>
      <Tool step={step} />
      {settings && (
        <span>
          Settings: <span className="trace-settings">{settings}</span>
        </span>
      )}
      {parent && <p>Edit parent: {parent}</p>}
    </>
  );
}

type Follow = (id: string) => void;

type StepsProps = { steps: (Step | Input)[]; follow: Follow; title: string; empty: string };

function Steps({ steps, follow, title, empty }: StepsProps) {
  const [first] = steps;
  if (!first)
    return (
      <div>
        <h3 className="project-label">{title}</h3>
        <p>{empty}</p>
      </div>
    );
  return (
    <div>
      <div className="trace-heading">
        <h3 className="project-label">{title}</h3>
        {"distance" in first && <span>Steps back from this revision</span>}
      </div>
      <ol className="trace-steps" aria-label={title}>
        {steps.map((step) => (
          <TraceStep key={step.id} step={step} follow={follow} />
        ))}
      </ol>
    </div>
  );
}

function TraceStep({ step, follow }: { step: Step | Input; follow: Follow }) {
  const description = useId();
  return (
    <li>
      <button
        type="button"
        disabled={step.unavailable}
        aria-label={step.unavailable ? step.label : `Follow ${step.label}`}
        aria-describedby={description}
        onClick={() => follow(step.id)}
      >
        <span className="trace-marker" aria-hidden="true">
          {"distance" in step ? step.distance : "→"}
        </span>
        <span>
          {step.label}
          <StepDetail step={step} id={description} />
        </span>
        {!step.unavailable && (
          <span className="trace-chevron" aria-hidden="true">
            ›
          </span>
        )}
      </button>
    </li>
  );
}

function StepDetail({ step, id }: { step: Step | Input; id: string }) {
  if (!("distance" in step))
    return (
      <span className="trace-meta" id={id}>
        <Tool step={step} />
      </span>
    );
  return (
    <span className="trace-meta" id={id}>
      <span className="trace-distance">{step.distance === 1 ? "Direct input" : `${step.distance} steps back`}.</span>
      <Tool step={step} />
      <span>Used in {step.usedIn.join("; ")}</span>
    </span>
  );
}

function Tool({ step }: { step: Step }) {
  const tool = step.derivation?.tool;
  if (!tool) return null;
  return (
    <span>
      Tool: <span>{tool}</span>
    </span>
  );
}
