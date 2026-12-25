import { fireEvent } from "@testing-library/dom";

/** Capture the request at the section boundary, without mounting Settings or Help. */
export function openSetupGuide(section: HTMLElement, button: HTMLElement) {
  const opened: unknown[] = [];
  section.addEventListener("learn-more", (event) => {
    if (event instanceof CustomEvent) opened.push(event.detail);
  });
  fireEvent.click(button);
  return opened;
}
