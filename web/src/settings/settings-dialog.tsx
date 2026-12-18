import { type ReactNode, useEffect, useEffectEvent, useId, useRef } from "react";
import "../confirm-dialog.css";

function focusOpener(opener: HTMLElement | null) {
  if (!opener?.isConnected || opener === document.body) return false;
  opener.focus();
  return document.activeElement === opener;
}

function openModal(node: HTMLDialogElement | null) {
  const opener = document.activeElement as HTMLElement | null;
  if (node && !node.open) node.showModal();
  return () => {
    if (node?.open) node.close();
    return focusOpener(opener);
  };
}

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
  const dialog = useRef<HTMLDialogElement>(null);
  const title = useRef<HTMLHeadingElement>(null);
  const titleId = useId();
  const getFallback = useEffectEvent(() => fallbackFocus?.());

  useEffect(() => {
    const closeAndFocusOpener = openModal(dialog.current);
    return () => {
      if (closeAndFocusOpener()) return;
      const fallback = getFallback();
      if (fallback?.isConnected) fallback.focus();
    };
  }, []);

  useEffect(() => {
    title.current?.focus();
  }, [heading]);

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
