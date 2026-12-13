import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { history, printer } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import { setAirDuct } from "../../data/printer-api";
import { CardFans } from "../fans";
import { PrinterCard } from "../printer-card";

describe("the air duct on a card", () => {
  test("shows one full label per mode, including an unselected mode and an unfamiliar mode", () => {
    fakeApi({});
    const shown = printer({ name: "H2C" });
    render(
      <CardFans
        printerId={shown.id}
        details={{ ...noDetails, air_duct: { mode: 0, modes: [0, 1, 2] } }}
        idle
        onSetAirDuct={(mode) => setAirDuct(shown, mode)}
      />,
    );
    expect(screen.getByRole("button", { name: "Air duct: Cooling", pressed: true }).textContent).toBe("Cooling");
    expect(screen.getByRole("button", { name: "Air duct: Heating", pressed: false }).textContent).toBe("Heating");
    expect(screen.getByRole("button", { name: "Air duct: mode 2", pressed: false }).textContent).toBe("Mode 2");
  });
});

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
    expect(panel.queryByRole("form", { name: "Set speed" })).toBeNull();
    expect(screen.queryByRole("button", { name: /^Air duct/ })).toBeNull();
  });
});
