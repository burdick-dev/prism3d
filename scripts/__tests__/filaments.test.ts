import { describe, expect, test } from "bun:test";
import { trim } from "../filaments";

/** A small dataset in the shape the Open Filament Database publishes. */
const dataset = {
  version: "2026.12.06",
  attribution: { text: "Filament data from the Open Filament Database (https://openfilamentdatabase.org)." },
  brands: [
    { id: "b1", name: "Bambu Lab" },
    { id: "b2", name: "Generic" },
  ],
  filaments: [
    {
      id: "f1",
      name: "PLA Basic",
      brand_id: "b1",
      material: "PLA",
      density: 1.24,
      min_print_temperature: 190,
      max_print_temperature: 230,
      min_bed_temperature: 35,
      max_bed_temperature: 45,
      slicer_settings: { bambustudio: { id: "GFA00" } },
    },
    {
      id: "f2",
      name: "PETG HF",
      brand_id: "b1",
      material: "PETG",
      min_print_temperature: 230,
      max_print_temperature: 260,
      min_bed_temperature: 0,
      max_bed_temperature: 0,
      slicer_settings: { bambustudio: { id: "GFG02" } },
    },
    { id: "f3", name: "PLA", brand_id: "b2", material: "PLA", slicer_settings: { orcaslicer: { id: "OF1" } } },
  ],
  variants: [
    { filament_id: "f1", name: "Cobalt Blue", color_hex: "#0056b8" },
    { filament_id: "f1", name: "Gradient", color_hex: "multi" },
    { filament_id: "f2", name: "Black", color_hex: "#000000" },
    { filament_id: "f3", name: "White", color_hex: "#FFFFFF" },
  ],
};

describe("the filament catalogue", () => {
  const catalogue = trim(dataset);

  test("keeps only filaments a printer can be matched to by Bambu id", () => {
    expect(catalogue.filaments.map((filament) => filament.bambu)).toEqual(["GFA00", "GFG02"]);
  });

  test("carries each filament's brand, temperatures, density, and named colours", () => {
    expect(catalogue.filaments[0]).toEqual({
      brand: "Bambu Lab",
      name: "PLA Basic",
      material: "PLA",
      bambu: "GFA00",
      density: 1.24,
      nozzle: [190, 230],
      bed: [35, 45],
      colors: [["Cobalt Blue", "#0056B8"]],
    });
  });

  test("leaves out a range the dataset gives as zero, and a density it does not give", () => {
    expect(catalogue.filaments[1]).toMatchObject({ bed: null, density: null, nozzle: [230, 260] });
  });

  test("keeps the dataset's version and credit", () => {
    expect(catalogue.version).toBe("2026.12.06");
    expect(catalogue.attribution).toContain("Open Filament Database");
  });
});
