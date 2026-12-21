import { useEffect, useState } from "react";
import { Banner } from "../../ui";
import { counted } from "../data/format";
import { introOf } from "../data/import-intro";
import { importing } from "../data/import-tally";
import { navigate, useArrivalFocus } from "../data/location";
import { MY_SPOOLS, mySpoolsAddress } from "../data/remembered-search";
import { useImport } from "../data/use-import";
import { useNarrow } from "../data/use-narrow";
import { Sections } from "../frame";
import { Link } from "../link";
import { CheckStep } from "./check-step";
import { FilamentsStep } from "./filaments-step";
import { FileStep } from "./file-step";
import { PlacesStep } from "./places-step";
import { Steps } from "./steps";
import "./import.css";
import "./import-check.css";

export const IMPORT_SPOOLS = "/filament/import";

type Flow = ReturnType<typeof useImport>;

/**
 * Import spools (#123 step 8, Figma 292:2992, 332:3041, 292:3567, 292:3842): a Spoolman or 3D
 * Filament Profiles export in four steps. Back keeps the choices; nothing is saved until Import.
 * Moving between steps puts focus on the heading, so the new step's fields come next.
 */
export function ImportSpools() {
  const flow = useImport();
  const narrow = useNarrow();
  const [step, setStep] = useState(1);
  const heading = useArrivalFocus<HTMLHeadingElement>();
  // Activity pauses effects during verification. Only a still-mounted,
  // visible import may navigate; leaving or switching profiles discards it.
  useEffect(() => {
    if (flow.committed) navigate(MY_SPOOLS);
  }, [flow.committed]);

  function go(to: number) {
    setStep(to);
    heading.current?.focus();
  }

  function next() {
    if (step < 4) return go(step + 1);
    void flow.commit();
  }

  return (
    <div className="import-spools">
      <Link className="back" href={mySpoolsAddress()}>
        ← My spools
      </Link>
      <header className="filament-header">
        <h1 ref={heading} tabIndex={-1}>
          Import spools
        </h1>
        <p>{introOf(step, flow.file?.name ?? "", flow.preview)}</p>
      </header>
      {narrow && <Sections />}
      <Steps step={step} narrow={narrow} />
      <StepView step={step} flow={flow} />
      {narrow && step === 4 && <p className="quiet">No changes have been made yet.</p>}
      {flow.error ? <Banner>{flow.error}</Banner> : null}
      <Actions step={step} flow={flow} back={() => go(step - 1)} next={next} />
    </div>
  );
}

const choosing = [FilamentsStep, PlacesStep, CheckStep];

/** The step's own fields: the file, then the choices the preview asks for. */
function StepView({ step, flow }: { step: number; flow: Flow }) {
  const { preview, draft, change } = flow;
  if (step === 1) return <FileStep flow={flow} />;
  if (!preview || !draft) return null;
  const Choosing = choosing[step - 2];
  return <Choosing preview={preview} draft={draft} change={change} />;
}

type ActionsProps = { step: number; flow: Flow; back: () => void; next: () => void };

function Actions({ step, flow, back, next }: ActionsProps) {
  return (
    <div className="import-actions">
      {step === 1 ? (
        <Link className="pill secondary" href={mySpoolsAddress()}>
          Cancel
        </Link>
      ) : (
        <button type="button" className="pill secondary" onClick={back}>
          Back
        </button>
      )}
      <button
        type="button"
        className="pill primary"
        disabled={!flow.draft || flow.busy || flow.committed}
        onClick={next}
      >
        {nextLabel(step, flow)}
      </button>
    </div>
  );
}

const nexts = ["Next: filaments", "Next: places", "Next: check"];

function nextLabel(step: number, flow: Flow): string {
  if (step < 4) return nexts[step - 1];
  return flow.busy ? "Importing…" : `Import ${spoolsImported(flow)}`;
}

const spoolsImported = ({ preview, draft }: Flow) =>
  preview && draft ? counted(importing(preview, draft), "spool", "spools") : "spools";
