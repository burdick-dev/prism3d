import { type FocusEvent, useEffect, useRef, useState } from "react";

const narrowViewport = "(width < 900px)"; // Matches the shell's CSS breakpoint.

export function useNarrowMenu() {
  const [open, setOpen] = useState(false);
  const sidebar = useRef<HTMLElement>(null);
  const button = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open) return;
    const viewport = window.matchMedia(narrowViewport);
    function outside(event: MouseEvent) {
      // Opening replaces the hamburger SVG with “Close” during this same click.
      const panel = sidebar.current;
      if (panel && event.composedPath().includes(panel)) return;
      // Honor outside controls that took focus. A tap on blank space leaves focus on the body.
      const active = document.activeElement;
      if (active === document.body || panel?.contains(active)) button.current?.focus({ preventScroll: true });
      setOpen(false);
    }
    function dismissOnEscape(event: KeyboardEvent) {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      setOpen(false);
      button.current?.focus({ preventScroll: true });
    }
    function resize() {
      if (!viewport.matches) setOpen(false);
    }
    document.addEventListener("click", outside);
    document.addEventListener("keydown", dismissOnEscape);
    viewport.addEventListener("change", resize);
    return () => {
      document.removeEventListener("click", outside);
      document.removeEventListener("keydown", dismissOnEscape);
      viewport.removeEventListener("change", resize);
    };
  }, [open]);

  function leave(event: FocusEvent<HTMLElement>) {
    if (open && event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) setOpen(false);
  }

  function select() {
    if (!open) return;
    setOpen(false);
    button.current?.focus({ preventScroll: true });
  }

  return { open, sidebar, button, leave, select, toggle: () => setOpen(!open) };
}
