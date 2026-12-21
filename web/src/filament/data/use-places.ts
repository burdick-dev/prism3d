import { useFilamentCapabilities } from "../host";
import { getPlaces } from "./places";
import { inPrinter } from "./printer-places";
import { keys, useRead } from "./query";

/** Places and every destination picker share the same view of available places. */
export function usePlaces() {
  const { printers } = useFilamentCapabilities();
  const { value, error } = useRead(keys.places, getPlaces);
  if (printers || !value) return { value, error };
  return { value: { ...value, places: value.places.filter((place) => !inPrinter(place)) }, error };
}
