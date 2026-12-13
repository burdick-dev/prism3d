/** A row's tick, such as step 3's Create or step 4's Import: its word beside it, named for its row. */
export function Tick({
  word,
  name,
  checked,
  onChange,
}: {
  word: string;
  name: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="import-check">
      <input type="checkbox" aria-label={name} checked={checked} onChange={(event) => onChange(event.target.checked)} />
      {word}
    </label>
  );
}
