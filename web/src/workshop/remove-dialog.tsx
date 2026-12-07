import { useId } from "react";
import { Banner, Button } from "../ui";
import type { Printer } from "./printers";

export function RemoveDialog({
  printer,
  notice,
  onCancel,
  onConfirm,
}: {
  printer: Printer;
  notice: string | null;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const title = useId();
  const detail = useId();
  return (
    <div className="scrim" onClick={onCancel}>
      <div
        role="alertdialog"
        aria-modal="true"
        aria-labelledby={title}
        aria-describedby={detail}
        className="dialog"
        onClick={(event) => event.stopPropagation()}
        onKeyDown={(event) => event.key === "Escape" && onCancel()}
      >
        <h2 id={title}>Remove {printer.name}?</h2>
        <p id={detail}>
          Prism3D stops watching this printer and forgets its address and API key. Nothing on the printer changes, and
          you can add it again later.
        </p>
        {notice ? <Banner>{notice}</Banner> : null}
        <div className="actions">
          <Button type="button" variant="secondary" autoFocus onClick={onCancel}>
            Cancel
          </Button>
          <Button type="button" className="danger" onClick={onConfirm}>
            Remove printer
          </Button>
        </div>
      </div>
    </div>
  );
}
