import { describe, expect, test } from "bun:test";
import { noDetails } from "../details";
import {
  availableControls,
  fleetCounts,
  formatLeft,
  idle,
  jobTitle,
  type Printer,
  progressPercent,
  reach,
  secondsLeft,
  slotLabel,
} from "../printers";
import { enclosureReadings, toolheadReadings } from "../readings";
import { printer, x1cModel } from "./fixtures";

describe("printer reach", () => {
  test("counts printing, idle, and offline machines, and paused, failed, and finished ones as needing attention", () => {
    const counts = fleetCounts([
      printer({ job_state: "printing", job_name: "bracket.gcode", job_progress: 0.64 }),
      printer({ id: "2", name: "Bench" }),
      printer({ id: "3", name: "Shelf", status: "unavailable" }),
      printer({ id: "4", job_state: "paused" }),
      printer({ id: "5", job_state: "error" }),
      printer({ id: "6", job_state: "complete" }),
    ]);
    expect(counts).toEqual({ printing: 1, attention: 3, idle: 1, offline: 1 });
  });

  test("a stopped job is Stopped, not Failed, and an ended job whose plate is cleared is Idle", () => {
    expect(reach(printer({ job_state: "cancelled" }))).toBe("stopped");
    expect(reach(printer({ job_state: "error" }))).toBe("failed");
    expect(reach(printer({ job_state: "complete" }))).toBe("finished");
    for (const job_state of ["complete", "cancelled", "error"]) {
      expect(reach(printer({ job_state, plate_cleared: true }))).toBe("idle");
    }
    const counts = fleetCounts([
      printer({ job_state: "cancelled" }),
      printer({ id: "2", job_state: "complete", plate_cleared: true }),
    ]);
    expect(counts).toEqual({ printing: 0, attention: 1, idle: 1, offline: 0 });
  });

  test("judges idleness by the last job state, as the service does, even when offline", () => {
    expect(idle(printer({ job_state: "standby" }))).toBe(true);
    expect(idle(printer({ status: "unavailable", job_state: "printing" }))).toBe(false);
    expect(idle(printer({ status: "unavailable", job_state: "paused" }))).toBe(false);
    expect(idle(printer({ job_state: null }))).toBe(false);
  });

  test("does not invent a job or a progress for a printer that is not reporting", () => {
    const offline = printer({ status: "unavailable", job_name: "old.gcode", job_progress: 0.2 });
    expect(reach(offline)).toBe("offline");
    expect(jobTitle(offline)).toBe("Not reporting");
    expect(progressPercent(offline)).toBeNull();
    expect(jobTitle(printer())).toBe("No active job");
    expect(progressPercent(printer({ job_state: "printing", job_progress: 0.64 }))).toBe(64);
  });
});

describe("available printer controls", () => {
  test.each([
    ["printing", true, false],
    ["paused", false, true],
  ] as const)("keeps the last %s job actions visible when offline, but not the light", (job_state, pause, resume) => {
    const controls = availableControls(printer({ status: "unavailable", job_state, light_on: false }));
    expect(controls).toMatchObject({ pause, resume, stop: true, online: false, light: false });
  });

  test("only a live, idle printer can offer reported motion", () => {
    const motion = { homed: "xyz", can_extrude: false, steps: [1, 10] };
    const reported = printer({ job_state: "complete", light_on: false, details: { ...noDetails, motion } });
    expect(availableControls(reported)).toMatchObject({ motion, online: true, light: true, stop: false });
    expect(availableControls({ ...reported, status: "unavailable" }).motion).toBeUndefined();
    expect(availableControls({ ...reported, job_state: null }).motion).toBeUndefined();
    expect(availableControls({ ...reported, job_state: "printing" }).motion).toBeUndefined();
    expect(availableControls(printer()).motion).toBeUndefined();
    expect(availableControls(printer()).light).toBe(false);
  });

  const accessCases: [string, Partial<Printer>, { monitoring: boolean; automatic: boolean }][] = [
    ["Moonraker", {}, { monitoring: false, automatic: true }],
    ["Bambu without consent", { model: x1cModel }, { monitoring: true, automatic: false }],
    [
      "Bambu with manual confirmation",
      { model: x1cModel, developer_mode: "unverified", bambu_controls: "manual" },
      { monitoring: false, automatic: false },
    ],
    [
      "verified Bambu",
      { model: x1cModel, developer_mode: "on", bambu_controls: "verified" },
      { monitoring: false, automatic: true },
    ],
    [
      "Bambu reporting Off",
      { model: x1cModel, developer_mode: "off", bambu_controls: "verified" },
      { monitoring: true, automatic: false },
    ],
  ];

  test.each(accessCases)("%s keeps command access separate from the reported light", (_, state, access) => {
    expect(availableControls(printer({ light_on: false, ...state }))).toMatchObject({ light: true, ...access });
  });
});

describe("printer readings", () => {
  test("estimates the time left from the time printed and the progress", () => {
    const running = printer({ job_state: "printing", job_progress: 0.25, print_duration: 1200 });
    expect(secondsLeft(running)).toBe(3600);
    expect(formatLeft(3600)).toBe("1 h left");
    expect(formatLeft(4320)).toBe("1 h 12 m left");
    expect(formatLeft(20)).toBe("1 m left");
    expect(secondsLeft(printer({ job_state: "printing", job_progress: 0.001, print_duration: 5 }))).toBeNull();
    expect(secondsLeft(printer({ job_progress: 0.5, print_duration: 600 }))).toBeNull();
    const estimated = printer({
      job_state: "printing",
      job_progress: 0.25,
      print_duration: 1200,
      remaining_seconds: 2220,
    });
    expect(secondsLeft(estimated)).toBe(2220);
  });

  test("shows every toolhead on a toolchanger and a single one as the nozzle", () => {
    const toolheads = ["T1", "T2", "T3", "T4"].map((label, index) => ({
      label,
      temperature: 20 + index,
      target: 0,
      active: index === 2,
    }));
    const four = toolheadReadings(printer({ toolheads }));
    expect(four.map((reading) => reading.label)).toEqual(["T1", "T2", "T3", "T4"]);
    expect(four.filter((reading) => reading.active).map((reading) => reading.label)).toEqual(["T3"]);
    const one = toolheadReadings(printer({ toolheads: [{ label: "T1", temperature: 200, target: 0, active: false }] }));
    expect(one).toMatchObject([{ label: "Nozzle", value: 200, active: false, several: false }]);
    expect(four.every((reading) => reading.several)).toBe(true);
    expect(toolheadReadings(printer({ nozzle_temp: 190 }))).toEqual([{ label: "Nozzle", value: 190 }]);
  });

  test.each([60, 0])("keeps a reported bed target of %i° on the bed reading", (target) => {
    const details = { ...noDetails, bed_target: target };
    const readings = enclosureReadings(printer({ bed_temp: 59.5, chamber_temp: 35, details }));
    expect(readings).toEqual([
      { label: "Bed", heater: "bed", value: 59.5, target },
      { label: "Chamber", heater: "chamber", value: 35 },
    ]);
  });

  test("does not infer a bed target or use one as a temperature", () => {
    expect(enclosureReadings(printer({ bed_temp: 60 }))).toEqual([{ label: "Bed", heater: "bed", value: 60 }]);
    const unknown = printer({ bed_temp: 60, details: { ...noDetails, bed_target: null } });
    expect(enclosureReadings(unknown)).toEqual([{ label: "Bed", heater: "bed", value: 60, target: null }]);
    expect(enclosureReadings(printer({ details: { ...noDetails, bed_target: 60 } }))).toEqual([]);
  });

  test("shows the chamber only when the printer reports one", () => {
    expect(enclosureReadings(printer({ bed_temp: 60 })).map((reading) => reading.label)).toEqual(["Bed"]);
    expect(enclosureReadings(printer({ bed_temp: 60, chamber_temp: 35 })).map((reading) => reading.label)).toEqual([
      "Bed",
      "Chamber",
    ]);
  });

  test("names a slot by its material, and says when it is empty", () => {
    expect(slotLabel({ index: 1, loaded: true, material: "PLA", color: "#FF8800" })).toBe("PLA");
    expect(slotLabel({ index: 2, loaded: true, material: null, color: null })).toBe("Loaded");
    expect(slotLabel({ index: 4, loaded: true, material: "PA-S", color: null })).toBe("PA Support");
    expect(slotLabel({ index: 3, loaded: false, material: null, color: null })).toBe("Empty");
  });
});
