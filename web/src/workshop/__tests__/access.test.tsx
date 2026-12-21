import { expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import { AccessContext } from "../../access";
import { canOperate } from "../data/access";
import { WorkshopScreen } from "../screen";
import { printer } from "./fixtures";
import { workshop } from "./workshop-api";

test("unrecognized job states never grant a Member control", () => {
  const member = { role: "member", profile: "grace", version: 1, printer_ids: null } as const;
  expect(canOperate(member, printer({ job_state: "preparing" }))).toBe(false);
  expect(canOperate(member, printer({ job_state: "complete" }))).toBe(true);
});

test("Guests monitor a print without commands, a light switch or a private fleet", async () => {
  const api = workshop([printer({ job_state: "printing", light_on: false })]);
  render(<WorkshopScreen />);
  await screen.findByRole("article", { name: "U1" });
  expect(screen.queryByRole("button", { name: /Pause|Stop|Add printer/ })).toBeNull();
  expect(screen.queryByRole("switch", { name: /Light/ })).toBeNull();
  expect(api.sent("GET", "/api/printers/prusa-connect")).toEqual([]);
  expect(api.sent("POST", "/api/printers/1/controls")).toEqual([]);
});

test("Members may operate an assigned idle printer but not another or an observed job", async () => {
  workshop([
    printer({ light_on: false }),
    printer({ id: "2", name: "Other", light_on: false }),
    printer({ id: "3", name: "Busy", job_state: "printing" }),
  ]);
  render(
    <AccessContext value={{ role: "member", profile: "grace", version: 1, printer_ids: ["1", "3"] }}>
      <WorkshopScreen />
    </AccessContext>,
  );
  expect(await screen.findByRole("switch", { name: "Light on U1" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Add printer|Stop|Pause/ })).toBeNull();
  const other = within(screen.getByRole("article", { name: "Other" }));
  expect(other.getByText(/Printer access restricted/)).toBeTruthy();
  expect(other.queryByRole("switch", { name: /Light/ })).toBeNull();
  expect(screen.getByText(/No verified print owner/)).toBeTruthy();
});
