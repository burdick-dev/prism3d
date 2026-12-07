import { useEffect, useId, useRef } from "react";
import { Banner, Button } from "../ui";
import type { Printer } from "./printers";

/**
 * A native modal dialog: focus stays inside, the page behind is inert, and Escape cancels.
 * Focus returns to whatever opened it.
 */
export function RemoveDialog({
  printer,
  notice,
  busy = false,
  onCancel,
  onConfirm,
}: {
  printer: Printer;
  notice: string | null;
  busy?: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const title = useId();
  const detail = useId();

  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    const node = dialog.current;
    if (node && !node.open) node.showModal();
    return () => {
      if (node?.open) node.close();
      opener?.focus();
    };
  }, []);

  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: a click on the backdrop cancels; Escape cancels through onCancel.
    <dialog
      ref={dialog}
      role="alertdialog"
      aria-modal="true"
      aria-labelledby={title}
      aria-describedby={detail}
      className="dialog"
      onCancel={(event) => {
        event.preventDefault();
        onCancel();
      }}
      onClick={(event) => event.target === event.currentTarget && onCancel()}
    >
      <div className="dialog-body">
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
          <Button type="button" className="danger" disabled={busy} onClick={onConfirm}>
            {busy ? "Removing…" : "Remove printer"}
          </Button>
        </div>
      </div>
    </dialog>
  );
}
