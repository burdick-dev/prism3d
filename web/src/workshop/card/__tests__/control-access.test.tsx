import { expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { printer, x1cModel } from "../../__tests__/fixtures";
import { ControlAccess } from "../control-access";

test("a conclusive Off shows monitoring rather than a saved manual grant", () => {
  const shown = printer({ model: x1cModel, developer_mode: "off", bambu_controls: "manual" });
  render(<ControlAccess printer={shown} onEdit={() => {}} />);
  expect(screen.getByRole("button", { name: "Monitoring only · Developer Mode is off" })).toBeTruthy();
  expect(screen.queryAllByText("Controls enabled manually")).toHaveLength(0);
});

test("verified controls do not show an access warning", () => {
  const shown = printer({ model: x1cModel, developer_mode: "on", bambu_controls: "verified" });
  render(<ControlAccess printer={shown} onEdit={() => {}} />);
  expect(screen.queryAllByRole("button")).toHaveLength(0);
});
