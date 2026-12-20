export function CheckedTime({ seconds }: { seconds: number }) {
  const checked = new Date(seconds * 1000);
  return (
    <time dateTime={checked.toISOString()}>
      Checked {checked.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}
    </time>
  );
}
