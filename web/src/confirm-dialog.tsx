import { type ReactNode, useId } from "react";
import { useVisibleModal } from "./dialog-visibility";
import { Banner, Button } from "./ui";
import "./confirm-dialog.css";

/**
 * Asks before a destructive action. A native modal dialog: focus stays inside, the page
 * behind is inert, Escape cancels, and focus returns to whatever opened it.
 */
export function ConfirmDialog({
  title,
  children,
  descriptionCode,
  confirm,
  busyConfirm,
  cancel = "Cancel",
  notice,
  noticeCode,
  busy = false,
  onCancel,
  onConfirm,
}: {
  title: string;
  children: ReactNode;
  /** Identifies the consequence described by the dialog, independently of its wording. */
  descriptionCode?: string | undefined;
  confirm: string;
  busyConfirm: string;
  cancel?: string;
  notice: string | null;
  /** Names what the notice stands for, for a test. */
  noticeCode?: string | undefined;
  busy?: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const { dialog } = useVisibleModal();
  const titleId = useId();
  const detailId = useId();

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
        <p id={detailId} data-warning={descriptionCode}>
          {children}
        </p>
        {notice ? <Banner code={noticeCode}>{notice}</Banner> : null}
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
