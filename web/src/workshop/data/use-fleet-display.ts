import { useEffect, useState } from "react";
import { type CameraCardMode, useCameraVisit } from "./camera-fleet";
import { type FleetLayout, useFleetPreference } from "./fleet-preference";

type CardLayout = Exclude<FleetLayout, "cameras">;
type DetailOverrides = Record<CardLayout, ReadonlySet<string>>;

function noOverrides(): DetailOverrides {
  return { cards: new Set(), compact: new Set() };
}

/** Presentational state belongs to the visit, not to an individual card or the saved default. */
export function useFleetDisplay() {
  const { data, isFetching, refetch } = useFleetPreference();
  const [temporary, setLayout] = useState<FleetLayout | null>(null);
  const [overrides, setOverrides] = useState(noOverrides);
  const cameraVisit = useCameraVisit();
  const layout = temporary ?? data?.layout ?? "cards";

  useEffect(() => {
    function restore(event: PageTransitionEvent) {
      // Back/Forward may restore this React tree rather than creating a new one.
      if (!event.persisted) return;
      setLayout(null);
      setOverrides(noOverrides());
      void refetch();
    }

    window.addEventListener("pageshow", restore);
    return () => window.removeEventListener("pageshow", restore);
  }, [refetch]);

  function toggle(id: string, cardLayout: CardLayout) {
    keepLayoutForInteraction();
    setOverrides((current) => {
      const next = new Set(current[cardLayout]);
      if (!next.delete(id)) next.add(id);
      return { ...current, [cardLayout]: next };
    });
  }

  function detailsFor(id: string) {
    if (layout === "cameras") return undefined;
    const overridden = overrides[layout].has(id);
    return { expanded: layout === "cards" ? !overridden : overridden, onToggle: () => toggle(id, layout) };
  }

  function showCameraCard(id: string, mode: CameraCardMode) {
    keepLayoutForInteraction();
    cameraVisit.show(id, mode);
  }

  function keepLayoutForInteraction() {
    // A late read must not close a panel the operator has already started using.
    if (isFetching) setLayout((selected) => selected ?? layout);
  }

  return { layout, setLayout, detailsFor, keepLayoutForInteraction, ...cameraVisit, showCameraCard };
}

export type FleetDisplay = ReturnType<typeof useFleetDisplay>;
