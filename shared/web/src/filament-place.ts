/** Place kinds in the inventory projection, also used by Settings to choose a sensor target. */
export type PlaceKind = "shelf" | "cabinet" | "dryer" | "ams" | "external" | "used";

export function isPrinterPlace(kind: PlaceKind) {
  return kind === "ams" || kind === "external";
}

export const roles = ["humidity", "temperature", "power", "energy"] as const;
export const placeRoleLabels = {
  humidity: "Humidity",
  temperature: "Temperature",
  power: "Live power",
  energy: "Cumulative energy",
};
