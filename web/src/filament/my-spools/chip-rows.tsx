import { Chip } from "../catalog/filters";
import { materialsOf, type SpoolFilters } from "../data/spool-filters";
import type { Shelf } from "../data/spools";
import type { Change } from "./counts";

type RowProps = { shelf: Shelf; filters: SpoolFilters; change: Change };

/** The materials row; a phone has none. */
export function ChipRows(props: RowProps) {
  return (
    <>
      <Materials {...props} />
    </>
  );
}

function Materials({ shelf, filters, change }: RowProps) {
  const materials = materialsOf(shelf.groups);
  if (materials.length < 2) return null;
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row.
    <div className="spool-materials" role="group" aria-label="Material">
      <Chip on={!filters.material} onClick={() => change({ material: null })}>
        All materials
      </Chip>
      {materials.map((material) => (
        <Chip key={material} on={filters.material === material} onClick={() => change({ material })}>
          {material}
        </Chip>
      ))}
    </div>
  );
}
