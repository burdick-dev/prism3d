import { useState } from "react";
import { Select } from "../../ui";
import type { Rotation } from "../data/camera";

/** Keep the draft independent of fleet updates and submit only a deliberate change. */
export function useCameraRotation(saved?: Rotation) {
  const [initial] = useState(saved);
  const [angle, setAngle] = useState(initial);
  const field = (
    <div>
      <Select
        label="Camera rotation"
        name={angle === initial ? undefined : "camera_rotation"}
        value={angle ?? ""}
        onChange={({ target }) => setAngle(target.value === "" ? undefined : (Number(target.value) as Rotation))}
      >
        <option value="">Camera default</option>
        {[0, 90, 180, 270].map((degrees) => (
          <option key={degrees} value={degrees}>
            {degrees}°
          </option>
        ))}
      </Select>
      <p className="hint">Rotates the workshop view clockwise. Camera default follows the camera’s own orientation.</p>
    </div>
  );
  return { angle, field };
}
