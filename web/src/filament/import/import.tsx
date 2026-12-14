import { useState } from "react";
import { Banner } from "../../ui";
import { counted } from "../data/format";
import { type Draft, type Preview, sourceNames } from "../data/import";
import { importing } from "../data/import-tally";
import { navigate, useArrivalFocus } from "../data/location";
import { useImport } from "../data/use-import";
import { Link } from "../link";
import { MY_SPOOLS } from "../my-spools/my-spools";
import { CheckStep } from "./check-step";
import { FilamentsStep } from "./filaments-step";
import { FileStep } from "./file-step";
import { PlacesStep } from "./places-step";
import { Steps } from "./steps";
import "./import.css";
import "./import-check.css";

export const IMPORT_SPOOLS = "/filament/import";

/**
 * Import spools (#123 step 8, Figma 292:2992, 332:3041, 292:3567, 292:3842): a Spoolman or 3D
 * Filament Profiles export in four steps. Back keeps the choices; nothing is saved until Import.
 */
export function ImportSpools() {
  const flow = useImport();
  const [step, setStep] = useState(1);
  const heading = useArrivalFocus<HTMLHeadingElement>();
  const { preview, draft } = flow;
  const ready = preview !== null && draft !== null;

  async function next() {
    if (step < 4) return setStep(step + 1);
    if (await flow.commit()) navigate(MY_SPOOLS);
  }

  return (
    <div className="import-spools">
      <Link className="back" href={MY_SPOOLS}>
        ← My spools
      </Link>
      <header className="filament-header">
        <h1 ref={heading} tabIndex={-1}>
          Import spools
        </h1>
        <p>{ready && step > 1 ? introOf(step, flow.file?.name ?? "", preview) : FIRST}</p>
      </header>
      <Steps step={step} />
      {step === 1 ? <FileStep flow={flow} /> : null}
      {ready && step === 2 ? <FilamentsStep preview={preview} draft={draft} change={flow.change} /> : null}
      {ready && step === 3 ? <PlacesStep preview={preview} draft={draft} change={flow.change} /> : null}
      {ready && step === 4 ? <CheckStep preview={preview} draft={draft} change={flow.change} /> : null}
      {flow.error ? <Banner>{flow.error}</Banner> : null}
      <div className="import-actions">
        {step === 1 ? (
          <Link className="pill secondary" href={MY_SPOOLS}>
            Cancel
          </Link>
        ) : (
          <button type="button" className="pill secondary" onClick={() => setStep(step - 1)}>
            Back
          </button>
        )}
        <button type="button" className="pill primary" disabled={!ready || flow.busy} onClick={() => void next()}>
          {ready ? nextLabel(step, preview, draft, flow.busy) : nextLabel(1)}
        </button>
      </div>
    </div>
  );
}

const FIRST =
  "Bring your spools over from a Spoolman or 3D Filament Profiles export file. Nothing is saved until you press Import on the last step.";

function nextLabel(step: number, preview?: Preview, draft?: Draft, busy = false): string {
  if (step === 1) return "Next: filaments";
  if (step === 2) return "Next: places";
  if (step === 3) return "Next: check";
  if (busy) return "Importing…";
  return `Import ${preview && draft ? counted(importing(preview, draft), "spool", "spools") : "spools"}`;
}

function introOf(step: number, name: string, preview: Preview): string {
  if (step === 2) return filamentsIntro(name, preview);
  if (step === 3) return placesIntro(preview);
  const here = preview.summary.already_here;
  const skipped =
    here > 0 ? ` ${here} ${here === 1 ? "is" : "are"} already here and ${here === 1 ? "is" : "are"} skipped.` : "";
  return `${name} from ${sourceNames[preview.file.source]}: ${counted(preview.file.spools, "spool", "spools")}.${skipped}`;
}

function filamentsIntro(name: string, preview: Preview): string {
  const { matched_filaments: matched, to_match_filaments: other } = preview.summary;
  const asks = [
    other > 0 ? `Choose for the other ${other}` : "",
    preview.differences.length > 0
      ? `confirm ${counted(preview.differences.length, "filament", "filaments")} whose spools differ`
      : "",
    preview.refills.some((refill) => refill.empty_grams !== null) ? "name the refills’ spool types" : "",
  ].filter(Boolean);
  const total = `${name} · ${matched} of ${counted(matched + other, "filament", "filaments")} matched the catalog.`;
  if (asks.length === 0) return total;
  const last = asks.length > 1 ? `, and ${asks.pop()}` : "";
  const sentence = asks.join(", ") + last;
  return `${total} ${sentence.charAt(0).toUpperCase()}${sentence.slice(1)}.`;
}

function placesIntro(preview: Preview): string {
  const stored = preview.places.locations.filter((location) => location.kind !== "on_printer");
  const count = (kind: string) => stored.filter((location) => location.kind === kind).length;
  const yours = count("yours");
  return (
    `${counted(stored.length, "location", "locations")} in the file. ${yours} ${yours === 1 ? "matches" : "match"} ` +
    `one of your places, ${count("close")} need you to pick, and ${count("new")} ${count("new") === 1 ? "is" : "are"} new.`
  );
}
