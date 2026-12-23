import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import type { LitElement } from "lit";
import { getPlaces, type Places } from "../data/places";
import { inPrinter } from "../data/printer-places";
import { keys, readValue, resource } from "../data/query";
import { capabilities } from "../host";

const placesResource = resource(keys.places, (context) => getPlaces(context));

/** The list and open destination pickers observe the same inventory answer. */
export class PlacesResource extends ResourceController<Places> {
  constructor(private readonly view: LitElement) {
    super(view);
  }

  override hostConnected() {
    super.hostConnected();
    this.use(runtimeFor(this.view.ownerDocument), placesResource);
  }

  get reading() {
    const { value, error } = readValue(this.value);
    if (!value || capabilities().printers) return { value, error };
    return { value: { ...value, places: value.places.filter((place) => !inPrinter(place)) }, error };
  }
}
