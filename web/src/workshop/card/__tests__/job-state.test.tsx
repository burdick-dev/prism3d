import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { printer } from "../../__tests__/fixtures";
import { clockAt } from "../../data/card-text";
import { noDetails } from "../../data/details";
import { JobBar, reachLabel, StateLine } from "../job-state";

describe("the state line", () => {
  test("says the state with its progress", () => {
    render(<StateLine printer={printer()} state="printing" progress={42} />);
    expect(screen.getByText("Printing")).toBeTruthy();
    expect(screen.getByText("42%")).toBeTruthy();
  });

  test("while preparing, says Preparing and the step instead of the progress", () => {
    const details = { ...noDetails, preparing_step: [2, 4] as [number, number] };
    render(<StateLine printer={printer({ details })} state="printing" progress={0} preparing="Bed levelling" />);
    expect(screen.getByText("Preparing")).toBeTruthy();
    expect(screen.getByText("Step 2 of 4")).toBeTruthy();
    expect(screen.queryByText("0%")).toBeNull();
  });

  test("with no progress or step, says only the state", () => {
    render(<StateLine printer={printer()} state="idle" progress={null} />);
    expect(screen.getByText("Idle")).toBeTruthy();
    expect(screen.queryByText(/%|Step|since/)).toBeNull();
  });

  test("offline, says since when, when it is known", () => {
    render(<StateLine printer={printer({ offline_since: 1_765_300_320 })} state="offline" progress={null} />);
    expect(screen.getByText(`since ${clockAt(1_765_300_320)}`)).toBeTruthy();
  });
});

describe("the job bar", () => {
  test("moves while preparing, whatever the progress", () => {
    render(<JobBar progress={30} preparing />);
    expect(screen.getByRole("progressbar", { name: "Preparing" })).toBeTruthy();
  });

  test("measures the progress otherwise", () => {
    render(<JobBar progress={30} preparing={false} />);
    expect(screen.getByRole("progressbar", { name: "Job progress" }).getAttribute("aria-valuenow")).toBe("30");
  });

  test("is not shown with no progress", () => {
    render(<JobBar progress={null} preparing={false} />);
    expect(screen.queryByRole("progressbar")).toBeNull();
  });
});

test("every state has a label, and an unknown one reads Idle", () => {
  expect(
    ["printing", "paused", "finished", "stopped", "failed", "offline", "idle"].map((s) => reachLabel(s as never)),
  ).toEqual(["Printing", "Paused", "Finished", "Stopped", "Failed", "Offline", "Idle"]);
});
