import { useEffect, useState } from "react";

/** Whether the window is phone-width, where the shell drops to its narrowest layout. */
export function useNarrow(): boolean {
  const sheet = "(max-width: 719px)";
  const query = () => (typeof window.matchMedia === "function" ? window.matchMedia(sheet) : null);
  const [narrow, setNarrow] = useState(() => query()?.matches ?? false);
  useEffect(() => {
    const list = query();
    if (!list) return;
    const change = () => setNarrow(list.matches);
    list.addEventListener("change", change);
    return () => list.removeEventListener("change", change);
  }, []);
  return narrow;
}
