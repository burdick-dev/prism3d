import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { ModelPicker } from "./model-picker";
import { PrinterCard } from "./printer-card";
import { printer, u1Model } from "./fixtures";

const generic = {
  id: "other-moonraker",
  name: "Other Moonraker printer",
  description: "Moonraker printer",
  protocol: "moonraker",
  drawing: "single" as const,
};

const toolheads = ["T1", "T2", "T3", "T4"].map((label, index) => ({
  label,
  temperature: index === 1 ? 210 : 22,
  target: 0,
  active: index === 1,
}));

describe("printer card", () => {
  test("a printing U1 shows four toolheads, the chamber, the time left, and the loaded slots", () => {
    const html = renderToStaticMarkup(
      <PrinterCard
        printer={printer({
          job_state: "printing",
          job_name: "drawer-pull.gcode",
          job_progress: 0.64,
          print_duration: 7680,
          toolheads,
          bed_temp: 60,
          chamber_temp: 35,
          slots: [
            { index: 1, loaded: true, material: "PLA", color: "#FF8800" },
            { index: 2, loaded: false, material: null, color: null },
          ],
        })}
      />,
    );
    expect(html).toContain('data-drawing="toolchanger"');
    expect(html).toContain("Enclosed four-toolhead");
    for (const label of ["T1", "T2", "T3", "T4", "Bed", "Chamber"]) expect(html).toContain(`<span>${label}</span>`);
    expect(html.match(/<em>Active<\/em>/g)?.length).toBe(1);
    expect(html).toContain("210°");
    expect(html).toContain("64%");
    expect(html).toContain("1 h 12 m left");
    expect(html).toContain("PLA");
    expect(html).toContain("Empty");
  });

  test("an offline printer shows no stale readings or slots", () => {
    const html = renderToStaticMarkup(
      <PrinterCard
        printer={printer({
          status: "unavailable",
          toolheads,
          chamber_temp: 35,
          slots: [{ index: 1, loaded: true, material: "PLA", color: null }],
        })}
      />,
    );
    expect(html).toContain("Not reachable");
    expect(html).not.toContain("Temperatures");
    expect(html).not.toContain("PLA");
  });

  test("a printer with an unknown model uses the plain drawing", () => {
    const html = renderToStaticMarkup(<PrinterCard printer={printer({ model: generic })} />);
    expect(html).toContain('data-drawing="single"');
  });
});

describe("model picker", () => {
  test("posts the first model by default and lists each with its drawing when open", () => {
    const closed = renderToStaticMarkup(<ModelPicker models={[u1Model, generic]} />);
    expect(closed).toContain('name="model" value="snapmaker-u1"');
    expect(closed).toContain('aria-expanded="false"');
    expect(closed).not.toContain('role="listbox"');
    expect(closed).toContain('role="combobox"');
    expect(closed).not.toContain("aria-activedescendant");
    const open = renderToStaticMarkup(<ModelPicker models={[u1Model, generic]} defaultOpen />);
    const active = open.match(/aria-activedescendant="([^"]+)"/)?.[1];
    expect(active).toBeTruthy();
    expect(open).toContain(`id="${active}" role="option" aria-selected="true"`);
    expect(open.match(/role="option"/g)?.length).toBe(2);
    expect(open).toContain('aria-selected="true"');
    expect(open).toContain('data-drawing="single"');
    expect(open).toContain("Other Moonraker printer");
  });

  test("keeps a chosen model", () => {
    const html = renderToStaticMarkup(<ModelPicker models={[u1Model, generic]} initial="other-moonraker" />);
    expect(html).toContain('name="model" value="other-moonraker"');
  });
});
