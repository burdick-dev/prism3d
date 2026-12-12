import {
  addBinding,
  type Binding,
  type Link,
  readClimateBindings,
  readPlaces,
  readPowerBindings,
  readPrinters,
  removeBinding,
} from "./binding-api";
import type { SensorType } from "./sensors";
import { useResource } from "./use-resource";

export type BindingStore = ReturnType<typeof useBindings>;

export function useBindings(type: SensorType) {
  const bindings = useResource(type === "power" ? readPowerBindings : readClimateBindings);
  const destinations = useResource(type === "power" ? readPrinters : readPlaces);

  return {
    bindings,
    destinations,
    async add(link: Link) {
      const result = await addBinding(type, link);
      if (result.ok) {
        const binding = result.data;
        bindings.update((current) => [...current.filter((item) => item.target !== binding.target), binding]);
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
