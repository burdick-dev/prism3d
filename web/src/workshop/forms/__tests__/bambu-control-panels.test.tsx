import { expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import { BambuEditControls } from "../bambu-edit-controls";
import { BambuResult } from "../bambu-panels";

const noop = () => {};

test("an unverified edit can continue monitoring but cannot change the choice while saving", () => {
  const props = { editing: true, onCancel: noop, onRetry: noop, onManual: noop, onChoose: noop };
  const { rerender } = render(<BambuResult {...props} mode="unverified" busy={false} />);
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Continue monitoring only" }).disabled).toBe(false);
  expect(screen.queryAllByRole("button", { name: "Check again" })).toHaveLength(0);

  rerender(<BambuResult {...props} mode="unverified" busy />);
  for (const name of ["Cancel", "I checked Developer Mode", "Saving…"]) {
    expect(screen.getByRole<HTMLButtonElement>("button", { name }).disabled).toBe(true);
  }
});

test("an unchecked connection can be rechecked but cannot request or withdraw manual controls", () => {
  render(<BambuEditControls staged={false} busy={false} onCheck={noop} onManual={noop} onMonitor={noop} />);
  const actions = within(screen.getByRole("region", { name: "Controls" }));
  expect(actions.getByText("Controls not checked for this connection")).toBeTruthy();
  expect(actions.getByRole("button", { name: "Recheck controls" })).toBeTruthy();
  expect(actions.queryAllByRole("button", { name: "I checked Developer Mode" })).toHaveLength(0);
  expect(actions.queryAllByRole("button", { name: "Return to monitoring only" })).toHaveLength(0);
});
