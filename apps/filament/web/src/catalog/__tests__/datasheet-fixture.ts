import type { Filament, FilamentPage } from "../../data/catalog";
import type { FilamentType, TypeValue } from "../../data/filament-type";
import { polyterra, result } from "./fixtures";

export const referenceUrl = "https://example.test/materials/thermal.pdf";
const tableValue: TypeValue = {
  default: { min: 54, max: 61 },
  usual: { min: 50, max: 70 },
  from_type: { id: "pla", name: "PLA" },
  source: "table",
  url: referenceUrl,
  count: null,
  level: null,
};
const type: FilamentType = {
  id: "tough-pla",
  name: "Tough PLA",
  base: "PLA",
  trait: "Tough",
  values: {
    density: {
      ...tableValue,
      default: { min: 1.23, max: 1.23 },
      from_type: { id: "tough-pla", name: "Tough PLA" },
      source: "catalog",
      count: 17,
      url: null,
    },
    glass_transition: tableValue,
    melting_temperature: { ...tableValue, default: null, usual: null },
    nozzle: { ...tableValue, default: { min: 185, max: 210 } },
  },
};

const sparseFilament: Filament = {
  ...polyterra.filament,
  type,
  data_sheet_url: "https://example.test/maker/sheet.pdf",
  safety_sheet_url: null,
  datasheet: [
    result("tensile_strength", "XY", 49, "MPa", { made: "printed", source: "maker" }),
    result("tensile_strength", "Z", 31, "MPa", { made: "printed", source: "maker" }),
    result("tensile_strength", "XY", 82, "MPa", { made: "moulded", source: "maker" }),
    result("tensile_strength", "Z", 63, "MPa", { source: "maker" }),
    result("tensile_strength", "Z", 55, "MPa", { made: "annealed", source: "maker" }),
    result("flexural_modulus", null, 1860, "MPa", { made: "moulded", source: "maker" }),
  ],
};

export const sparseSheet: FilamentPage = { ...polyterra, filament: sparseFilament };
export const noSheet: FilamentPage = {
  ...sparseSheet,
  filament: { ...sparseFilament, density: null, datasheet: [], data_sheet_url: null },
};
