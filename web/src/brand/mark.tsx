import { nozzle, spectrum } from "../../../shared/web/src/brand-mark";

/** The Prism3D mark: a nozzle laying down the spectrum. The nozzle takes the text color. */
export function Mark({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 48 49" fill="none" aria-hidden="true" focusable="false">
      {spectrum.map(([color, path]) => (
        <path key={color} d={path} style={{ fill: `var(--spectrum-${color})` }} />
      ))}
      <path d={nozzle} fill="currentColor" />
      <rect x="18.225" width="11.55" height="6.3" rx="1.68" fill="currentColor" />
    </svg>
  );
}
