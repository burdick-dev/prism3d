import { useState } from "react";
import { Select } from "../../ui";
import type { ProjectHistory } from "../data/file-api";
import { LibraryReadFeedback } from "../library/parts";
import { type Detail, type Summary, useSnapshot } from "./api";
import { changes, current } from "./changes";

type Props = { snapshot: Detail; list: Summary[]; history: ProjectHistory };

export function Compare({ snapshot, list, history }: Props) {
  const [target, setTarget] = useState("");
  return (
    <div className="snapshot-compare">
      <Select label="Compare with" value={target} onChange={(event) => setTarget(event.currentTarget.value)}>
        <option value="">Choose a comparison</option>
        <option value="current">Current project</option>
        {list
          .filter((item) => item.id !== snapshot.id)
          .map(({ id, name }) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
      </Select>
      {target && (
        <section aria-label="Changes" aria-live="polite">
          <p>Changes from {snapshot.name} to the selected version:</p>
          {target === "current" ? (
            <Changes items={changes(snapshot, current(history))} />
          ) : (
            <Other from={snapshot} id={target} />
          )}
        </section>
      )}
    </div>
  );
}

function Other({ from, id }: { from: Detail; id: string }) {
  const target = useSnapshot(from.project_id, id);
  if (target.isSuccess) return <Changes items={changes(from, target.data)} />;
  return <LibraryReadFeedback query={target} loading="Comparing…" failure="This comparison is unavailable." />;
}

function Changes({ items }: { items: ReturnType<typeof changes> }) {
  if (!items.length) return <p>No changes to files or models.</p>;
  return (
    <ul>
      {items.map(({ id, text }) => (
        <li key={id}>{text}</li>
      ))}
    </ul>
  );
}
