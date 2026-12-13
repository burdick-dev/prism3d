import { Field } from "../../ui";
import { locationMaxLength } from "../data/requests";

export function LocationField({ saved }: { saved?: string | null }) {
  return (
    <Field
      label="Location (optional)"
      name="location"
      defaultValue={saved ?? ""}
      maxLength={locationMaxLength}
      placeholder="e.g. Workshop or Lab"
      hint="Leave blank for No location."
    />
  );
}
