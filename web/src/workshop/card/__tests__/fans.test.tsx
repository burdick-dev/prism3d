import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { history, printer } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import { PrinterCard } from "../printer-card";

describe("the fans on a card without controls", () => {
  test("open their graph but offer no Set speed, and the air duct is not offered", async () => {
    const user = userEvent.setup();
    fakeApi({ "GET /api/printers/1/history": { body: history() } });
    const details = {
      ...noDetails,
      fans: [{ label: "Part", percent: 0, id: "1" }],
      air_duct: { mode: 0, modes: [0, 1] },
    };
    render(<PrinterCard printer={printer({ name: "H2C", details })} />);
    await user.click(screen.getByRole("button", { name: /^Part/ }));
    const panel = within(screen.getByRole("dialog", { name: "Part fan" }));
    const samples = await panel.findByRole("table", { name: "Part fan history" });
    expect(within(samples).getAllByRole("row")[1].textContent).toContain("25%");
    expect(panel.queryByText("Details")).toBeNull();
    expect(panel.queryByRole("button", { name: "Set speed" })).toBeNull();
    expect(screen.queryByRole("button", { name: /^Air duct/ })).toBeNull();
  });
});
