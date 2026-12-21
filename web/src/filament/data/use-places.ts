import { useStandaloneFilament } from "../host";
import { getPlaces } from "./places";
import { inPrinter } from "./printer-places";
import { keys, useRead } from "./query";

/** Places and every destination picker share the same view of available places. */
export function usePlaces() {
  const standalone = useStandaloneFilament();
  const { value, error } = useRead(keys.places, getPlaces);
  if (!standalone || !value) return { value, error };
  return { value: { ...value, places: value.places.filter((place) => !inPrinter(place)) }, error };
}
