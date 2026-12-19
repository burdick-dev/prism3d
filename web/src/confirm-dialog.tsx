import { type ReactNode, useContext, useEffect, useId, useRef } from "react";
import { DialogVisibility } from "./dialog-visibility";
import { Banner, Button } from "./ui";
import "./confirm-dialog.css";

/**
 * Asks before a destructive action. A native modal dialog: focus stays inside, the page
 * behind is inert, Escape cancels, and focus returns to whatever opened it.
 */
export function ConfirmDialog({
  title,
  children,
  confirm,
  busyConfirm,
  cancel = "Cancel",
  notice,
  busy = false,
  onCancel,
  onConfirm,
}: {
  title: string;
  children: ReactNode;
  confirm: string;
  busyConfirm: string;
  cancel?: string;
  notice: string | null;
  busy?: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const opener = useRef<HTMLElement>(null);
  const titleId = useId();
  const detailId = useId();
  const visible = useContext(DialogVisibility);

  useEffect(() => {
    if (!visible) return;
    opener.current ??= document.activeElement as HTMLElement | null;
    const node = dialog.current;
    if (node && !node.open) node.showModal();
    return () => {
      if (node?.open) node.close();
      opener.current?.focus();
    };
  }, [visible]);

  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: a click on the backdrop cancels; Escape cancels through onCancel.
    <dialog
      ref={dialog}
      role="alertdialog"
      aria-modal="true"
      aria-labelledby={titleId}
      aria-describedby={detailId}
      className="dialog"
      onCancel={(event) => {
        event.preventDefault();
        onCancel();
      }}
      onClick={(event) => event.target === event.currentTarget && onCancel()}
    >
      <div className="dialog-body">
        <h2 id={titleId}>{title}</h2>
        <p id={detailId}>{children}</p>
        {notice ? <Banner>{notice}</Banner> : null}
        <div className="actions">
          <Button type="button" variant="secondary" autoFocus onClick={onCancel}>
            {cancel}
          </Button>
          <Button type="button" className="danger" disabled={busy} onClick={onConfirm}>
            {busy ? busyConfirm : confirm}
          </Button>
        </div>
      </div>
    </dialog>
  );
}
