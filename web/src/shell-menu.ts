import { type FocusEvent, useCallback, useEffect, useRef, useState } from "react";

const narrowViewport = "(width < 900px)"; // Matches the shell's CSS breakpoint.

export function useNarrowMenu() {
  const [open, setOpen] = useState(false);
  const sidebar = useRef<HTMLElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const settingsLink = useRef<HTMLAnchorElement>(null);
  const widthButton = useRef<HTMLButtonElement>(null);
  const dismiss = useCallback(() => {
    setOpen(false);
    button.current?.focus({ preventScroll: true });
  }, []);

  useEffect(() => {
    const panel = sidebar.current;
    if (!open || !panel) return;
    const viewport = window.matchMedia(narrowViewport);
    const outside = (event: MouseEvent) => {
      // Opening replaces the hamburger SVG with “Close” during this same click.
      if (event.composedPath().includes(panel)) return;
      // Honor outside controls that took focus. A tap on blank space leaves focus on the body.
      const active = document.activeElement;
      if (active === document.body || panel.contains(active)) dismiss();
      else setOpen(false);
    };
    function dismissOnEscape(event: KeyboardEvent) {
      if (event.key === "Escape" && !event.defaultPrevented) dismiss();
    }
    function resize() {
      if (viewport.matches) return;
      // Desktop CSS can blur a phone-only control before this listener runs.
      const active = document.activeElement;
      const lostFocus = [document.body, button.current, settingsLink.current].some((element) => element === active);
      if (lostFocus) {
        widthButton.current?.focus({ preventScroll: true });
      }
      setOpen(false);
    }
    document.addEventListener("click", outside);
    document.addEventListener("keydown", dismissOnEscape);
    viewport.addEventListener("change", resize);
    return () => {
      document.removeEventListener("click", outside);
      document.removeEventListener("keydown", dismissOnEscape);
      viewport.removeEventListener("change", resize);
    };
  }, [open, dismiss]);

  function leave(event: FocusEvent<HTMLElement>) {
    if (open && event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) setOpen(false);
  }

  function select() {
    if (open) dismiss();
  }

  return { open, sidebar, button, settingsLink, widthButton, leave, select, toggle: () => setOpen(!open) };
}
