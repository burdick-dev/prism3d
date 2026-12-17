import { type FormEvent, useState } from "react";
import { Banner, Button, Field } from "../../ui";
import { areas, noName, noScope } from "./clients";

/** One area's row: its name, what it covers, and a Read tick and, where the area can be changed, Write. */
function AreaRow({
  area,
  chosen,
  onChange,
}: {
  area: (typeof areas)[number];
  chosen: Set<string>;
  onChange: (scope: string, on: boolean) => void;
}) {
  const tick = (access: "read" | "write", word: string) => {
    const scope = `${area.key}:${access}`;
    return (
      <label className="scope-tick">
        <input
          type="checkbox"
          aria-label={`${area.name}: ${access}`}
          checked={chosen.has(scope)}
          onChange={(event) => onChange(scope, event.target.checked)}
        />
        {word}
      </label>
    );
  };
  return (
    <li className="scope-area">
      <div>
        <p className="provider-name">{area.name}</p>
        <p>{area.what}</p>
      </div>
      {tick("read", "Read")}
      <span className="scope-write">{area.write ? tick("write", "Write") : null}</span>
    </li>
  );
}

/** What keeps a registration from being sent, or null when it can be. */
function problemWith(name: string, chosen: Set<string>): string | null {
  if (!name.trim()) return noName;
  return chosen.size === 0 ? noScope : null;
}

/** Registering a client: its name and what it may do. */
export function RegisterForm({
  busy,
  onRegister,
  onCancel,
}: {
  busy: boolean;
  onRegister: (name: string, scopes: string[]) => Promise<boolean>;
  onCancel: () => void;
}) {
  const [name, setName] = useState("");
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [problem, setProblem] = useState<string | null>(null);

  function change(scope: string, on: boolean) {
    setChosen((current) => {
      const next = new Set(current);
      if (on) next.add(scope);
      else next.delete(scope);
      return next;
    });
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    const problem = problemWith(name, chosen);
    setProblem(problem);
    if (problem) return;
    if (await onRegister(name.trim(), [...chosen])) onCancel();
  }

  return (
    <form className="register-client" onSubmit={(event) => void submit(event)}>
      <div className="register-fields">
        <Field label="Name" value={name} maxLength={80} onChange={(event) => setName(event.target.value)} />
        <fieldset>
          <legend>What it may do</legend>
          <ul className="scope-areas">
            {areas.map((area) => (
              <AreaRow key={area.key} area={area} chosen={chosen} onChange={change} />
            ))}
          </ul>
        </fieldset>
      </div>
      {problem ? <Banner>{problem}</Banner> : null}
      <div className="actions">
        <Button type="submit" disabled={busy}>
          Register
        </Button>
        <Button type="button" variant="secondary" disabled={busy} onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </form>
  );
}
