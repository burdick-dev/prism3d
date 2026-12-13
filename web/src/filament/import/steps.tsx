const names = ["File", "Filaments", "Places", "Check and import"];

/** Where the import is: steps done carry a tick, the current one is bold (Figma 292:3245). */
export function Steps({ step }: { step: number }) {
  return (
    <ol className="import-steps" aria-label="Steps">
      {names.map((name, index) => {
        const number = index + 1;
        const state = number < step ? "done" : number === step ? "current" : "later";
        return (
          <li key={name} className={state} aria-current={state === "current" ? "step" : undefined}>
            <span className="import-step-dot" aria-hidden="true">
              {state === "done" ? "✓" : number}
            </span>
            <span className="import-step-name">{name}</span>
          </li>
        );
      })}
    </ol>
  );
}
