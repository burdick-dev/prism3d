import { Banner, Button, Select } from "../../ui";
import type { StorageLocation } from "../data/library-api";
import type { useDestination, useImportDestination } from "../data/use-destination";
import { LibraryReadFeedback } from "./parts";
import "./destination.css";

export function SaveTo({ choice }: { choice: ReturnType<typeof useImportDestination> }) {
  if (choice.pinned)
    return (
      <div className="project-destination">
        Save to <strong>{choice.pinned.destination.name}</strong>
      </div>
    );
  return <Destination choice={choice} label="Save to" />;
}

export function Destination({
  choice,
  label,
  disabled,
}: {
  choice: ReturnType<typeof useDestination>;
  label: "Save to" | "To";
  disabled?: boolean;
}) {
  const { query, locations, selected, choose } = choice;
  if (query.isPending || query.isError) {
    return (
      <LibraryReadFeedback
        query={query}
        loading="Loading storage locations…"
        failure="Could not load storage locations."
      />
    );
  }
  if (query.isFetching) return <p role="status">Refreshing storage locations…</p>;
  if (locations.length === 0) {
    const action = label === "To" ? "Add another location" : "Add a location";
    return <Unavailable message={`${action} in Settings → Projects, then try again.`} refresh={choice.refresh} />;
  }
  const single = label === "Save to" && locations.length === 1 ? locations[0] : undefined;
  return (
    <>
      <div className="project-destination">
        {single ? (
          <SingleDestination location={single} choice={choice} />
        ) : (
          <Select
            label={label}
            value={selected?.id ?? ""}
            disabled={disabled}
            onChange={(event) => choose(event.currentTarget.value)}
          >
            <option value="" disabled>
              Choose a location
            </option>
            {locations.map(locationOption)}
          </Select>
        )}
      </div>
      {!locations.some(({ available }) => available) ? (
        <Unavailable message="No available storage locations." refresh={choice.refresh} />
      ) : null}
    </>
  );
}

function SingleDestination({
  location,
  choice,
}: {
  location: StorageLocation;
  choice: ReturnType<typeof useDestination>;
}) {
  return (
    <>
      Save to
      {location.available && !choice.selected ? (
        <Button type="button" onClick={() => choice.choose(location.id)}>
          Use {location.name}
        </Button>
      ) : (
        <strong>
          {location.name}
          {location.available ? "" : " · Unavailable"}
        </strong>
      )}
    </>
  );
}

function locationOption({ id, name, available, is_default }: StorageLocation) {
  return (
    <option key={id} value={id} disabled={!available}>
      {name}
      {is_default ? " · Default" : ""}
      {available ? "" : " · Unavailable"}
    </option>
  );
}

function Unavailable({ message, refresh }: { message: string; refresh: () => void }) {
  return (
    <>
      <Banner>{message}</Banner>
      <Button type="button" variant="secondary" onClick={refresh}>
        Try again
      </Button>
    </>
  );
}
