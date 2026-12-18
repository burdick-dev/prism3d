import { createContext, type ReactNode, useContext, useState } from "react";

type Open = (render: (dismiss: () => void) => ReactNode, revisionId?: string) => void;
const Context = createContext<Open | null>(null);

// A refresh can move the trigger to a different group (or remove it). Keep the
// draft, pending upload and retry receipt mounted for the life of the dialog.
export function FileDialogs({ children }: { children: ReactNode }) {
  const [dialog, setDialog] = useState<ReactNode>(null);
  const open: Open = (render, revisionId) => {
    const trigger = document.activeElement;
    setDialog(
      render(() => {
        setDialog(null);
        const row = revisionId && document.getElementById(`revision-${revisionId}`);
        const target = trigger?.isConnected ? trigger : row;
        if (target instanceof HTMLElement) target.focus({ preventScroll: true });
      }),
    );
  };
  return (
    <Context.Provider value={open}>
      {children}
      {dialog}
    </Context.Provider>
  );
}

export function useFileDialog() {
  const open = useContext(Context);
  if (!open) throw new Error("File actions require FileDialogs.");
  return open;
}
