import type { Climate } from "../data/place-climate";
import "./climate.css";

export function PlaceClimate({ climate }: { climate?: Climate }) {
  if (!climate) return null;
  return (
    <ul className="place-climate" aria-label="External climate">
      {climate.humidity ? (
        <li>
          <span>Humidity</span>
          <strong>{climate.humidity}</strong>
        </li>
      ) : null}
      {climate.temperature ? (
        <li>
          <span>Temperature</span>
          <strong>{climate.temperature}</strong>
        </li>
      ) : null}
    </ul>
  );
}
