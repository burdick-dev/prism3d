import type { ComponentProps } from "react";
import { SettingsDialog } from "../settings-dialog";
import "./add-sensor.css";

export function SensorDialog({ children, ...props }: Omit<ComponentProps<typeof SettingsDialog>, "className">) {
  return (
    <SettingsDialog className="ha-device-dialog" {...props}>
      {children}
    </SettingsDialog>
  );
}
