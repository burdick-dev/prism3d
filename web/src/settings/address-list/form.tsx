import { type FormEvent, useState } from "react";
import { Banner, Button, Field } from "../../ui";
import { noAddress, noName } from "./requests";

/** What keeps an entry from being sent, or null when it can be. */
function problemWith(network: string, name: string): string | null {
  if (!network.trim()) return noAddress;
  return name.trim() ? null : noName;
}

/** Adding an entry: the address or range, and what is there, with `hint` saying what belongs. */
export function AddForm({
  hint,
  busy,
  onAdd,
  onCancel,
}: {
  hint: string;
  busy: boolean;
  /** Answers null once the entry is added, or why it was not. */
  onAdd: (network: string, name: string) => Promise<string | null | undefined>;
  onCancel: () => void;
}) {
  const [network, setNetwork] = useState("");
  const [name, setName] = useState("");
  const [problem, setProblem] = useState<string | null>(null);

  async function submit(event: FormEvent) {
    event.preventDefault();
    const found = problemWith(network, name);
    setProblem(found);
    if (found) return;
    const refused = await onAdd(network.trim(), name.trim());
    if (refused === null) onCancel();
    else if (refused) setProblem(refused);
  }

  return (
    <form className="add-address" onSubmit={(event) => void submit(event)}>
      <div className="register-fields">
        <Field
          label="Address"
          value={network}
          inputMode="text"
          autoComplete="off"
          spellCheck={false}
          onChange={(event) => setNetwork(event.target.value)}
        />
        <Field label="What it is" value={name} maxLength={80} onChange={(event) => setName(event.target.value)} />
        <p className="hint">{hint}</p>
      </div>
      {problem ? <Banner>{problem}</Banner> : null}
      <div className="actions">
        <Button type="submit" disabled={busy}>
          Add
        </Button>
        <Button type="button" variant="secondary" disabled={busy} onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </form>
  );
}
