import type { KeptReason, PrintUpload } from "../data/print-uploads";

const day = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short" });
const DAY = 86_400_000;

export const onDay = (time: string | number) => day.format(new Date(time));
export const recoverableUntil = () => onDay(Date.now() + 7 * DAY);

/** Whole days left, or null when removal is more than three days away. */
export function soon({ state, removes_at }: PrintUpload) {
  if (state !== "unused" || !removes_at) return null;
  const days = Math.max(0, Math.ceil((Date.parse(removes_at) - Date.now()) / DAY));
  return days <= 3 ? days : null;
}

// The reason a person can do least about comes first.
const order: KeptReason[] = ["unconfirmed_print", "print", "recorded_print", "library", "pinned"];
const kept: Record<KeptReason, string> = {
  unconfirmed_print: "A print may have started · Kept",
  print: "Needed by a print · Kept",
  recorded_print: "Kept with the print record · Won't expire",
  library: "Attached to a Library project · Won't expire",
  pinned: "Pinned · Won't expire",
};

export function keptReason({ reasons }: PrintUpload): KeptReason | undefined {
  return order.find((reason) => reasons.includes(reason));
}

export function status(upload: PrintUpload) {
  const date = upload.removes_at && onDay(upload.removes_at);
  if (upload.state === "unused") return `Not used yet · Removed automatically on ${date}`;
  if (upload.state === "discarded") return `Discarded · Recoverable until ${date}`;
  const reason = keptReason(upload);
  return reason ? kept[reason] : "Kept";
}
