import { labelHref, SPOOL_SLOTS } from "../label-card";

/** The spool's label, opened in a new tab to print, as Add a spool's Save and print label shows it. */
export function LabelLink({ code }: { code: string }) {
  return (
    <a href={labelHref({ spool: code }, "png", "hex", SPOOL_SLOTS)} target="_blank" rel="noreferrer">
      {`Label for ${code}`}
    </a>
  );
}
