export const appPorts = { filament: 4181, printers: 4182, projects: 4183 } as const;

export function browserApp(value: string | undefined): keyof typeof appPorts {
  switch (value) {
    case "filament":
    case "printers":
    case "projects":
      return value;
    default:
      throw new Error("Set PRISM3D_BROWSER_APP to filament, printers, or projects");
  }
}
