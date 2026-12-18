import { Button } from "../../ui";

/** An entry of an address list: what is there, its address or range, and a line on its use. */
export type Entry = { id: string; name: string; network: string };

/** The entries of an address list, each with its Remove button. */
export function Entries<Listed extends Entry>({
  entries,
  line,
  busy,
  onRemove,
}: {
  entries: Listed[];
  line: (entry: Listed) => string;
  busy: boolean;
  onRemove: (entry: Listed) => void;
}) {
  return (
    <div className="providers">
      {entries.map((entry) => (
        <article key={entry.id} className="provider">
          <div>
            <p className="provider-name">{entry.name}</p>
            <p className="client-scopes">{entry.network}</p>
            <p>{line(entry)}</p>
          </div>
          <Button
            type="button"
            variant="secondary"
            disabled={busy}
            aria-label={`Remove ${entry.name}`}
            onClick={() => onRemove(entry)}
          >
            Remove
          </Button>
        </article>
      ))}
    </div>
  );
}
