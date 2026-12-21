import { useQuery } from "@tanstack/react-query";
import { workshopClient } from "./query";

type UsbCamera = { id: string; name: string };

async function read(signal: AbortSignal): Promise<UsbCamera[]> {
  const response = await fetch("/api/printers/usb-cameras", { credentials: "same-origin", cache: "no-store", signal });
  if (!response.ok) throw new Error("Could not load USB cameras");
  const { devices } = await response.json();
  if (
    !Array.isArray(devices) ||
    devices.some(({ id, name }) => !id || typeof id !== "string" || typeof name !== "string")
  )
    throw new Error("Invalid USB camera list");
  return devices;
}

/** Only the open admin picker needs host device names. Refresh explicitly after plugging a camera in. */
export function useUsbCameras() {
  return useQuery(
    {
      queryKey: ["usb-cameras"],
      queryFn: ({ signal }) => read(signal),
      gcTime: 0,
      staleTime: 0,
      refetchOnWindowFocus: false,
    },
    workshopClient,
  );
}
