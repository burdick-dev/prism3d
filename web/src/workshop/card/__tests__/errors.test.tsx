import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { printer } from "../../__tests__/fixtures";
import type { PrinterError } from "../../data/errors";
import { type Control, fleetCounts } from "../../data/printers";
import { PrinterCard } from "../printer-card";

function actions(sent: Control[] = []) {
  return {
    busy: false,
    onEdit() {},
    onRemove() {},
    onControl(control: Control) {
      sent.push(control);
    },
    onStop() {},
    onPlateCleared: async () => ({ ok: true as const }),
  };
}

const clogged: PrinterError = {
  message: "extrusion.clogged",
  category: "extrusion",
  level: "stop",
  place: "job",
  title: "Nozzle may be clogged",
  detail: "The extruder couldn't push filament. Clear the nozzle before the next print.",
  code: "HMS 0C00-0300-0002-001C",
  link: "https://e.bambulab.com/index.php?e=0C0003000002001C&s=device_hms&lang=en",
};

const ranOut: PrinterError = {
  message: "filament.ran_out",
  category: "filament",
  level: "act",
  place: "job",
  title: "Filament ran out",
  detail: "Load the same filament in that slot, then resume.",
};

const job = { job_name: "bracket.gcode", job_progress: 0.42 };

test("a Bambu print error gives guidance before offering a labeled reference link", () => {
  const cardError = {
    message: "hardware.sd_write_protected",
    category: "hardware",
    place: "job",
    level: "act",
    title: "SD card is write-protected",
    detail:
      "Check whether the card is writable on a computer. If it stays read-only, replace it with a compatible card.",
    code: "0500-4016",
    link: "https://wiki.bambulab.com/en/hms/error-code",
    link_label: "Bambu error-code reference",
  } satisfies PrinterError;
  render(<PrinterCard printer={printer({ ...job, job_state: "paused", errors: [cardError] })} />);
  const panel = within(screen.getByRole("region", { name: cardError.title }));
  expect(panel.getByText(/check whether the card is writable on a computer/i)).toBeTruthy();
  expect(panel.getByText("0500-4016").closest("a")).toBeNull();
  expect(panel.getByRole("link", { name: /Bambu error-code reference/ }).getAttribute("href")).toBe(cardError.link);
});

/** Needs a person, Filament runs out, and Failed (Figma, Event workflows). */
describe("a printer card with an error", () => {
  test("a failed job shows its Stop error with the code linked, and Plate cleared apart from it", () => {
    render(<PrinterCard printer={printer({ ...job, job_state: "error", errors: [clogged] })} actions={actions()} />);
    const panel = screen.getByRole("region", { name: "Nozzle may be clogged" });
    expect(within(panel).getByText("Stop")).toBeTruthy();
    expect(within(panel).getByText(clogged.detail)).toBeTruthy();
    const code = within(panel).getByRole("link", { name: /HMS 0C00-0300-0002-001C/ });
    expect(code.getAttribute("href")).toBe(clogged.link ?? "");
    expect(within(panel).queryByRole("button")).toBeNull();
    expect(screen.getByRole("button", { name: "Plate cleared" })).toBeTruthy();
    expect(screen.getByRole("status").textContent).toBe("Stop: Nozzle may be clogged");
  });

  test("a paused job's Act error leaves Resume to the controls, which resume the job", async () => {
    const sent: Control[] = [];
    render(
      <PrinterCard printer={printer({ ...job, job_state: "paused", errors: [ranOut] })} actions={actions(sent)} />,
    );
    const panel = screen.getByRole("region", { name: "Filament ran out" });
    expect(within(panel).getByText("Act")).toBeTruthy();
    expect(within(panel).queryByRole("link")).toBeNull();
    expect(within(panel).queryByRole("button")).toBeNull();
    const resume = screen.getAllByRole("button", { name: "Resume" });
    expect(resume).toHaveLength(1);
    await userEvent.click(resume[0] as HTMLElement);
    expect(sent).toEqual(["resume"]);
  });

  test("an error raised while Back online shows is announced in its place", () => {
    const back = { ...job, job_state: "printing", offline_for: 240 };
    const { rerender } = render(<PrinterCard printer={printer(back)} />);
    const status = screen.getByRole("status");
    expect(status.textContent).toBe("Back online · offline for 4 m");
    rerender(<PrinterCard printer={printer({ ...back, job_state: "paused", errors: [ranOut] })} />);
    expect(screen.getByRole("status")).toBe(status);
    expect(status.textContent).toBe("Act: Filament ran out");
  });

  test("a printer's own words show in place of a code, unlinked", () => {
    const failed: PrinterError = {
      message: "printer.failed",
      category: "printer",
      level: "stop",
      place: "job",
      title: "Print failed",
      detail: "The printer ended the job with an error.",
      said: "Heater extruder not heating at expected rate",
    };
    render(<PrinterCard printer={printer({ ...job, job_state: "error", errors: [failed] })} />);
    const panel = screen.getByRole("region", { name: "Print failed" });
    expect(within(panel).getByText("Heater extruder not heating at expected rate")).toBeTruthy();
    expect(within(panel).queryByRole("link")).toBeNull();
  });

  test("a Check error, an idle printer, and an offline one show no panel", () => {
    const check: PrinterError = { ...clogged, level: "check", title: "Extrusion may be poor" };
    const cases = [
      printer({ ...job, job_state: "printing", errors: [check] }),
      printer({ id: "2", job_state: "standby", errors: [clogged] }),
      printer({ id: "3", ...job, job_state: "error", plate_cleared: true, errors: [clogged] }),
      printer({ id: "4", ...job, status: "unavailable", job_state: "paused", errors: [ranOut] }),
    ];
    for (const shown of cases) {
      const { unmount } = render(<PrinterCard printer={shown} />);
      const title = shown.errors?.[0]?.title ?? "";
      expect(screen.queryByRole("region", { name: title })).toBeNull();
      expect(screen.queryByText(title)).toBeNull();
      unmount();
    }
  });

  test("a print still running with a Stop or Act error needs attention; one with a Check error does not", () => {
    const counts = fleetCounts([
      printer({ ...job, job_state: "printing", errors: [clogged] }),
      printer({ id: "2", ...job, job_state: "printing", errors: [{ ...clogged, level: "check" }] }),
    ]);
    expect(counts).toEqual({ printing: 1, attention: 1, idle: 0, offline: 0 });
  });

  test("a print still running needs attention for a Stop on another part, such as a heater fault", () => {
    const heaterFault: PrinterError = {
      ...clogged,
      message: "temperature.heater_fault",
      place: "heater",
      heater: "bed",
    };
    const counts = fleetCounts([printer({ ...job, job_state: "printing", errors: [heaterFault] })]);
    expect(counts.attention).toBe(1);
  });
});

test("a paused U1 shows what to check and links the raw code to the matching toolhead guide", () => {
  const fault = {
    message: "hardware.toolhead_pickup_failed",
    category: "hardware",
    place: "job",
    level: "act",
    title: "Toolhead couldn’t attach",
    detail: "Check that the toolhead is seated squarely in its dock and that nothing is blocking it before retrying.",
    code: "0002-0523-0001-0021",
    link: "https://wiki.snapmaker.com/en/snapmaker_u1/troubleshooting/u1_toolhead_2_picking_failure",
  } satisfies PrinterError;
  render(<PrinterCard printer={printer({ ...job, job_state: "paused", errors: [fault] })} />);
  const panel = within(screen.getByRole("region", { name: fault.title }));
  expect(panel.getByText(/seated squarely in its dock/)).toBeTruthy();
  expect(panel.getByRole("link", { name: /0002-0523-0001-0021/ }).getAttribute("href")).toBe(fault.link);
});

test("an undocumented U1 fault shows the general pause guidance and raw code, without a link", () => {
  const fault = {
    message: "printer.needs_person",
    category: "printer",
    place: "job",
    level: "act",
    title: "Printer needs a person",
    detail: "The printer has paused and is waiting for someone at the printer.",
    code: "0002-0523-0000-0035",
  } satisfies PrinterError;
  render(<PrinterCard printer={printer({ ...job, job_state: "paused", errors: [fault] })} />);
  const panel = within(screen.getByRole("region", { name: fault.title }));
  expect(panel.getByText(fault.detail)).toBeTruthy();
  expect(panel.getByText(fault.code)).toBeTruthy();
  expect(panel.queryByRole("link")).toBeNull();
});
