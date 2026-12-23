import { type ReactNode, useEffect, useId, useRef } from "react";
import { useVisibleModal } from "../dialog-visibility";
import "../confirm-dialog.css";

export function SettingsDialog({
  className,
  heading,
  busy,
  onCancel,
  fallbackFocus,
  children,
}: {
  className: string;
  heading: string;
  busy: boolean;
  onCancel: () => void;
  fallbackFocus?: () => HTMLElement | null;
  children: ReactNode;
}) {
  const { dialog, visible } = useVisibleModal(fallbackFocus);
  const title = useRef<HTMLHeadingElement>(null);
  const titleId = useId();

  useEffect(() => {
    if (visible) title.current?.focus();
  }, [heading, visible]);

  return (
    <dialog
      ref={dialog}
      aria-labelledby={titleId}
      className={`dialog ${className}`}
      onCancel={(event) => {
        event.preventDefault();
        if (!busy) onCancel();
      }}
    >
      <div className="dialog-body">
        <h2 id={titleId} ref={title} tabIndex={-1}>
          {heading}
        </h2>
        {children}
      </div>
    </dialog>
  );
}
