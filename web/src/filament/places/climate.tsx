import { useAccess } from "../../access";
import { type Climate, placeRoleLabels } from "../data/place-climate";
import "./climate.css";

export function PlaceClimate({ climate }: { climate?: Climate | undefined }) {
  const admin = useAccess().role === "admin";
  if (!climate?.length) return null;
  return (
    <ul className="place-climate" aria-label="External climate">
      {climate.map(({ role, value, device }, index) => (
        <li key={role}>
          <span className={value === "Unavailable" ? undefined : "visually-hidden"}>{placeRoleLabels[role]} </span>
          <strong>{value}</strong>
          {admin && device && device !== climate[index + 1]?.device ? <small>{device}</small> : null}
        </li>
      ))}
    </ul>
  );
}
