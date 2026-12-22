import { type ReactNode, useState } from "react";
import { Button } from "../../ui";
import type { Calibration, PlateAction, Reference, Result } from "./data";
import { Photo } from "./photo";

const guidance = {
  change: "Inspect the highlighted area for a part or debris. Remove anything left and check again.",
  match:
    "The plate looks similar to an empty reference. Small or low-contrast objects may be missed. Always inspect it in person before starting.",
  lighting: "The lighting is too different. Restore the reference lighting or add an empty reference in this light.",
  alignment:
    "Large changes may mean an obstruction or a shifted camera. Inspect the plate and check the camera position before trying again.",
  proportions: "The image proportions changed. Check the camera settings and recalibrate with a new photo.",
};

function comparable({ verdict }: Result) {
  return verdict === "match" || verdict === "change";
}

function Outcome({ result, closest }: { result: Result; closest?: Reference | undefined }) {
  const { verdict, ratio } = result;
  const compared = comparable(result);
  const title = verdict === "match" ? "No obvious change" : "Possible obstruction";
  return (
    <section className="plate-result" data-verdict={verdict}>
      <h2>{compared ? title : "Unable to compare"}</h2>
      <p>{guidance[verdict]}</p>
      {compared && (
        <dl>
          {ratio !== null && (
            <div>
              <dt>Visible area changed</dt>
              <dd>{(ratio * 100).toFixed(1)}%</dd>
            </div>
          )}
          {closest && (
            <div>
              <dt>Closest reference</dt>
              <dd>{closest.name}</dd>
            </div>
          )}
        </dl>
      )}
    </section>
  );
}

type Props = { data: Calibration; action: PlateAction; children: ReactNode };

export function Comparison({ data, action, children }: Props) {
  const { result, busy, submit } = action;
  const closest = data.references.find(({ id }) => id === result?.reference_id);
  return (
    <>
      <section className="card plate-camera">
        {result ? (
          <Views result={result} closest={closest} area={data.area} />
        ) : (
          <>
            <h2>Plate camera</h2>
            <div className="plate-placeholder">
              {busy ? "Checking plate…" : "Check now to compare a fresh photo with your empty references."}
            </div>
          </>
        )}
        <div>
          <Button disabled={busy} onClick={() => submit({ action: "check" })}>
            {result ? "Check again" : "Check now"}
          </Button>
        </div>
      </section>
      <div className="plate-side">
        <div aria-live="polite">
          {result && <Outcome result={result} closest={closest} />}
          {action.error && <h2>Unable to compare</h2>}
        </div>
        {children}
      </div>
    </>
  );
}

const views = ["Current", "Reference", "Changes"] as const;

function Views({
  result,
  closest,
  area,
}: {
  result: Result;
  closest?: Reference | undefined;
  area: Calibration["area"];
}) {
  const [view, setView] = useState<(typeof views)[number]>(result.verdict === "change" ? "Changes" : "Current");
  const reference = view === "Reference" ? closest : undefined;
  const available = { Current: true, Reference: !!closest, Changes: comparable(result) };
  return (
    <>
      <header>
        <h2>Plate camera</h2>
        <fieldset aria-label="Photo view" className="plate-buttons">
          {views.map((choice) => (
            <Button
              key={choice}
              aria-pressed={choice === view}
              variant={choice === view ? "primary" : "secondary"}
              disabled={!available[choice]}
              onClick={() => setView(choice)}
            >
              {choice}
            </Button>
          ))}
        </fieldset>
      </header>
      <Photo
        area={area}
        image={reference?.image ?? result.image}
        alt={reference ? `Empty reference: ${reference.name}` : "Current plate photo"}
        marks={view === "Changes" ? result.marks : undefined}
      />
      <p className="hint">
        {view === "Changes" ? "Orange marks changed areas." : (reference?.name ?? "Current plate photo")}
      </p>
    </>
  );
}
