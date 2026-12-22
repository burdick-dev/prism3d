import { useEffect } from "react";
import { STREAM } from "../../filament-events";
import { installed } from "../../lit-slice/document";
import { keys, refresh } from "./query";

let streaming = false;

/** Like the printer list, poll only while the corresponding stream is down. */
export const holderPoll = () => (streaming ? false : 30_000);

/** A missed move can concern either end of a transfer. Read all visible holders, not sensor slots. */
function watchHolders() {
  if (!installed("filament") || typeof EventSource === "undefined") return;
  const source = new EventSource(STREAM);
  const changed = () => void refresh(keys.holders);
  source.addEventListener("open", () => {
    streaming = true;
    changed();
  });
  source.addEventListener("error", () => {
    if (!streaming) return;
    streaming = false;
    changed();
  });
  for (const kind of ["spools", "places", "reset"]) source.addEventListener(kind, changed);
  return () => {
    source.close();
    streaming = false;
  };
}

let visible = 0;
let stop: (() => void) | undefined;

/** One filament stream for the expanded cards, independent of the printer stream. */
export function useHolderChanges() {
  useEffect(() => {
    visible++;
    stop ??= watchHolders();
    return () => {
      if (--visible > 0) return;
      stop?.();
      stop = undefined;
    };
  }, []);
}
