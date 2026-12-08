import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { printer } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import { PrinterCard } from "../printer-card";

describe("the fans on a card without controls", () => {
  test("are shown but do not open, and the air duct is not offered", () => {
    const details = {
      ...noDetails,
      fans: [{ label: "Part", percent: 0, id: "1" }],
      air_duct: { mode: 0, modes: [0, 1] },
    };
    render(<PrinterCard printer={printer({ name: "H2C", details })} />);
    expect(screen.getByText("Part")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^Part/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /^Air duct/ })).toBeNull();
  });
});
