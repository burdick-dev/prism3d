import { useCallback } from "react";
import { useFilamentCapabilities } from "../../filament/host";
import {
  type Binding,
  type Link,
  readClimateBindings,
  readPlaces,
  readPowerBindings,
  readPrinters,
  removeBinding,
  saveBinding,
} from "./binding-api";
import type { SensorType } from "./sensors";
import { useResource } from "./use-resource";

export type BindingStore = ReturnType<typeof useBindings>;

export function useBindings(type: SensorType, configured: boolean) {
  const { printers } = useFilamentCapabilities();
  const power = type === "power";
  const available = !power || (configured && printers);
  const bindings = useResource(power ? readPowerBindings : readClimateBindings, available);
  const hasBindings = bindings.result?.ok === true && bindings.result.data.length > 0;
  const places = useCallback((signal: AbortSignal) => readPlaces(signal, printers), [printers]);
  const destinations = useResource(power ? readPrinters : places, available && (configured || hasBindings));

  return {
    bindings,
    destinations,
    hasBindings,
    async save(link: Link) {
      const result = await saveBinding(type, link);
      if (result.ok) {
        const binding = result.data;
        bindings.update((current) =>
          link.revision === undefined
            ? [...current, binding]
            : current.map((item) => (item.target === link.target && item.revision === link.revision ? binding : item)),
        );
      } else if (result.status === 409) {
        bindings.retry();
      }
      return result;
    },
    async remove(binding: Binding) {
      const result = await removeBinding(type, binding);
      if (result.ok) {
        bindings.update((current) =>
          current.filter((item) => item.target !== binding.target || item.revision !== binding.revision),
        );
      } else if (result.status === 409) {
        bindings.retry();
      }
      return result;
    },
  };
}
