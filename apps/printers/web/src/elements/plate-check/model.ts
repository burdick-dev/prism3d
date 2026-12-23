export type PrinterId = string;
export type Point = readonly [number, number];
export type Area = readonly [Point, Point, Point, Point];

export interface Reference {
  readonly id: string;
  readonly name: string;
  readonly image: string;
}

export interface Calibration {
  readonly name: string;
  readonly revision: string;
  readonly area: Area | null;
  readonly references: readonly Reference[];
  readonly trigger: "review" | "preparation" | null;
  readonly pre_print_enabled: boolean;
}

export interface Preview {
  readonly image: string;
  readonly token: string;
}

export interface Result {
  readonly image: string;
  readonly verdict: "change" | "match" | "lighting" | "alignment" | "proportions";
  readonly reference_id: string | null;
  readonly ratio: number | null;
  readonly marks: readonly number[];
}

export type Command =
  | { readonly action: "preview" }
  | { readonly action: "check" }
  | { readonly action: "area"; readonly area: Area }
  | {
      readonly action: "add";
      readonly token: string;
      readonly name: string;
      readonly confirmed: true;
      readonly area: Area;
    }
  | { readonly action: "remove"; readonly id: string }
  | { readonly action: "automatic"; readonly enabled: boolean };

export const maxReferences = 5;

export function hasCalibration(data: Calibration) {
  return data.area !== null && data.references.length > 0;
}
