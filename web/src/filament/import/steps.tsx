const names = ["File", "Filaments", "Places", "Check and import"];

type State = "done" | "current" | "later";

const stateOf = (number: number, step: number): State =>
  number < step ? "done" : number === step ? "current" : "later";

/** Where the import is: steps done carry a tick, the current one is bold (Figma 292:3245). */
export function Steps({ step, narrow }: { step: number; narrow: boolean }) {
  if (narrow) {
    return (
      <p className="quiet" aria-current="step">
        {step} of {names.length} · {names[step - 1]}
      </p>
    );
  }
  return (
    <ol className="import-steps" aria-label="Steps">
      {names.map((name, index) => (
        <StepItem key={name} name={name} number={index + 1} state={stateOf(index + 1, step)} />
      ))}
    </ol>
  );
}

function StepItem({ name, number, state }: { name: string; number: number; state: State }) {
  return (
    <li className={state} aria-current={state === "current" ? "step" : undefined}>
      <span className="import-step-dot" aria-hidden="true">
        {state === "done" ? "✓" : number}
      </span>
      <span className="import-step-name">{name}</span>
    </li>
  );
}
