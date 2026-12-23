import { describe, expect, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { description } from "../../../__tests__/a11y";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { history, printer } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import { setAirDuct } from "../../data/printer-api";
import { CardFans } from "../fans";
import { PrinterCard } from "../printer-card";

function ductCard(idle: boolean) {
  const shown = printer();
  return (
    <CardFans
      printerId={shown.id}
      details={{ ...noDetails, air_duct: { mode: 0, modes: [0, 1] } }}
      idle={idle}
      onSetAirDuct={(mode) => setAirDuct(shown, mode)}
    />
  );
}

const controlPath = "/api/printers/1/controls";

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

  test("keeps the print lock explanation reachable by keyboard without sending a command", async () => {
    const api = fakeApi({ [`POST ${controlPath}`]: { status: 204 } });
    const user = userEvent.setup();
    render(ductCard(false));
    const heating = screen.getByRole("button", { name: "Air duct: Heating" });

    await user.tab();
    await user.tab();
    expect(document.activeElement === heating).toBe(true);
    expect(heating.getAttribute("aria-disabled")).toBe("true");
    expect(description(heating)).toBe("The air duct can be switched when the printer is idle.");
    await user.keyboard("{Enter}");
    await user.click(heating);
    expect(api.sent("POST", controlPath)).toEqual([]);
  });

  test("waits for a requested change, then shows the refusal without changing the reported mode", async () => {
    const pending = Promise.withResolvers<{ status: number; body: { error: string } }>();
    const api = fakeApi({ [`POST ${controlPath}`]: () => pending.promise });
    const user = userEvent.setup();
    render(ductCard(true));
    const cooling = screen.getByRole<HTMLButtonElement>("button", { name: "Air duct: Cooling", pressed: true });
    const heating = screen.getByRole<HTMLButtonElement>("button", { name: "Air duct: Heating", pressed: false });

    await user.click(cooling);
    await user.click(heating);
    expect(api.sent("POST", controlPath).map(({ body }) => body)).toEqual([{ control: "set_air_duct", mode: 1 }]);
    expect(heating.disabled).toBe(true);
    await act(async () => pending.resolve({ status: 409, body: { error: "printing" } }));
    expect(screen.getByRole("alert").textContent).toBe("The air duct can be switched when the printer is idle.");
    expect(cooling.getAttribute("aria-pressed")).toBe("true");
    expect(heating.disabled).toBe(false);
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
    const cells = within(nth(within(samples).getAllByRole("row"), 1)).getAllByRole("cell");
    expect(cells.map((cell) => cell.textContent)).toEqual(["25%", "60%"]);
    expect(panel.queryByText("Details")).toBeNull();
    expect(panel.queryByRole("form", { name: "Set speed" })).toBeNull();
    expect(screen.queryByRole("button", { name: /^Air duct/ })).toBeNull();
  });
});
