import { useRef, useState } from "react";

/** Runs one write at a time. `busy` disables the buttons that start one while it runs. */
export function useOneAtATime() {
  const [busy, setBusy] = useState(false);
  const running = useRef(false);
  function run(work: () => Promise<unknown>) {
    if (running.current) return;
    running.current = true;
    setBusy(true);
    void work().finally(() => {
      running.current = false;
      setBusy(false);
    });
  }
  return { busy, run };
}
