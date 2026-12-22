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

type DestinationProps = {
  choice: ReturnType<typeof useDestination>;
  label: "Save to" | "To";
  disabled?: boolean;
};

export function Destination(props: DestinationProps) {
  const { query, locations } = props.choice;
  if (!query.isSuccess) {
    return (
      <LibraryReadFeedback
        query={query}
        loading="Loading storage locations…"
        failure="Could not load storage locations."
      />
    );
  }
  if (query.isFetching) return <p role="status">Refreshing storage locations…</p>;
  return (
    <>
      {locations.length > 0 ? (
        <div className="project-destination">
          <DestinationControl {...props} />
        </div>
      ) : null}
      <Availability choice={props.choice} label={props.label} />
    </>
  );
}

function DestinationControl({ choice, label, disabled }: DestinationProps) {
  const { locations, selected, choose } = choice;
  if (label === "Save to" && locations.length === 1 && locations[0]) {
    return <SingleDestination location={locations[0]} choice={choice} />;
  }
  return (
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

function Availability({ choice, label }: DestinationProps) {
  const { locations, refresh } = choice;
  if (locations.some(({ available }) => available)) return null;
  const action = label === "To" ? "Add another location" : "Add a location";
  const message =
    locations.length === 0 ? `${action} in Settings → Library, then try again.` : "No available storage locations.";
  return (
    <>
      <Banner code={locations.length === 0 ? "no_location" : "none_available"}>{message}</Banner>
      <Button type="button" variant="secondary" onClick={refresh}>
        Try again
      </Button>
    </>
  );
}
