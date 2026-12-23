import { expect, jest, mock, test } from "bun:test";
import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ConnectionSummary, SavedSecret } from "../saved-connection";

const noop = () => {};

test("a connected or checking summary does not render saved connection details", () => {
  const details = <p>http://printer.example</p>;
  const actions = { onTest: noop, onEdit: noop, details, identity: <p>Brave Search</p> };
  const { rerender } = render(<ConnectionSummary {...actions} status={{ state: "connected" }} />);
  expect(screen.getByRole("status").getAttribute("data-state")).toBe("connected");
  expect(screen.queryByText("http://printer.example")).toBeNull();
  expect(screen.getByText("Brave Search")).toBeTruthy();
  rerender(<ConnectionSummary {...actions} status={{ state: "disconnected" }} testing />);
  expect(screen.getByRole("status").getAttribute("data-state")).toBe("checking");
  expect(screen.queryByText("http://printer.example")).toBeNull();
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Edit connection" }).disabled).toBe(true);
});

test("checking hides previous failure diagnostics and success restores the last checked time", () => {
  const checkedAt = "2026-01-10T12:00:00Z";
  const fields = { details: <p>Saved secret</p>, onTest: noop, onEdit: noop };
  const refused = { state: "not_connected", reason: "Could not reach provider.", checked_at: checkedAt } as const;
  const { rerender } = render(<ConnectionSummary {...fields} status={refused} />);
  const status = within(screen.getByRole("status"));
  expect(status.getByText("Could not reach provider.")).toBeTruthy();
  expect(status.getByRole("time").getAttribute("datetime")).toBe(checkedAt);
  expect(screen.getByText("Saved secret")).toBeTruthy();

  rerender(<ConnectionSummary {...fields} status={refused} testing />);
  expect(screen.queryByText(/could not reach provider/i)).toBeNull();
  expect(screen.queryByText(/checked/i)).toBeNull();
  expect(screen.queryByText("Saved secret")).toBeNull();

  rerender(<ConnectionSummary {...fields} status={{ state: "connected", checked_at: checkedAt }} />);
  expect(screen.getByText(/checked/i).getAttribute("datetime")).toBe(checkedAt);
  expect(screen.queryByText("Saved secret")).toBeNull();
});

const statusTime = "2026-01-10T12:00:00Z";

test.each([
  [{ state: "connected", checked_at: statusTime }, "Checked "],
  [{ state: "not_connected", checked_at: statusTime }, "Checked "],
  [{ state: "disconnected", disconnected_at: statusTime }, ""],
] as const)("a dated %j status ages while the summary remains open", (status, prefix) => {
  jest.useFakeTimers();
  try {
    jest.setSystemTime(new Date("2026-01-10T12:00:30Z"));
    render(<ConnectionSummary status={status} onTest={noop} onEdit={noop} />);
    expect(screen.getByText(`${prefix}just now`).getAttribute("datetime")).toBe(statusTime);

    act(() => jest.advanceTimersByTime(30_000));
    expect(screen.getByText(`${prefix}1 min. ago`).getAttribute("datetime")).toBe(statusTime);

    act(() => jest.advanceTimersByTime(2 * 60_000));
    expect(screen.getByText(`${prefix}3 min. ago`).getAttribute("datetime")).toBe(statusTime);
  } finally {
    cleanup();
    jest.useRealTimers();
  }
});

test("the clock runs only while a valid relative time is displayed", () => {
  jest.useFakeTimers();
  try {
    const idleTimers = jest.getTimerCount();
    const actions = { onTest: noop, onEdit: noop };
    const dated = { state: "connected", checked_at: statusTime } as const;
    const invalid = { state: "connected", checked_at: "not a date" } as const;
    const { rerender, unmount } = render(<ConnectionSummary {...actions} status={invalid} />);
    expect(screen.queryByText(/checked/i)).toBeNull();
    expect(jest.getTimerCount()).toBe(idleTimers);

    rerender(<ConnectionSummary {...actions} status={dated} />);
    expect(jest.getTimerCount()).toBe(idleTimers + 1);
    rerender(<ConnectionSummary {...actions} status={dated} testing />);
    expect(screen.queryByText(/checked/i)).toBeNull();
    expect(jest.getTimerCount()).toBe(idleTimers);

    rerender(<ConnectionSummary {...actions} status={dated} />);
    expect(jest.getTimerCount()).toBe(idleTimers + 1);
    unmount();
    expect(jest.getTimerCount()).toBe(idleTimers);
  } finally {
    cleanup();
    jest.useRealTimers();
  }
});

test("a disconnected summary exposes a reason, diagnostics, and an immediate retry", async () => {
  const retry = mock();
  render(
    <ConnectionSummary
      status={{ state: "disconnected", reason: "Home Assistant stopped answering" }}
      details={<p>http://printer.example</p>}
      showBolt
      onTest={retry}
      onEdit={noop}
    />,
  );
  const status = screen.getByRole("status");
  expect(status.getAttribute("data-state")).toBe("disconnected");
  expect(within(status).getByText("Home Assistant stopped answering")).toBeTruthy();
  expect(screen.getByText("http://printer.example")).toBeTruthy();
  await userEvent.setup().click(screen.getByRole("button", { name: "Try now" }));
  expect(retry).toHaveBeenCalledTimes(1);
});

test("a refused connection makes Edit the primary available action and leaves Remove available", async () => {
  const edit = mock();
  const remove = mock();
  render(
    <ConnectionSummary
      status={{ state: "not_connected", reason: "The provider refused the saved key." }}
      onTest={noop}
      onEdit={edit}
      onRemove={remove}
      removeLabel="Remove key"
    />,
  );
  const user = userEvent.setup();
  expect(screen.getByRole("status").getAttribute("data-state")).toBe("not_connected");
  await user.click(screen.getByRole("button", { name: "Edit connection" }));
  await user.click(screen.getByRole("button", { name: "Remove key" }));
  expect(edit).toHaveBeenCalledTimes(1);
  expect(remove).toHaveBeenCalledTimes(1);
});

test("the saved secret choice never renders a credential field", async () => {
  const toggle = mock();
  const { rerender } = render(<SavedSecret kind="token" replacing={false} onToggle={toggle} />);
  const user = userEvent.setup();
  expect(screen.getByText("Saved token will be kept")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Replace token" }));
  rerender(<SavedSecret kind="token" replacing onToggle={toggle} />);
  await user.click(screen.getByRole("button", { name: "Keep saved token" }));
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(toggle).toHaveBeenCalledTimes(2);
});
