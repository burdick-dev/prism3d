/** The Prism3D mark: a nozzle laying down the spectrum. The nozzle takes the text colour. */
export function Mark({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 48 49" fill="none" aria-hidden="true" focusable="false">
      <path d="M24 20.01 25.913 23.427h-3.826Z" style={{ fill: "var(--spectrum-red)" }} />
      <path d="M21.359 24.727h5.282l1.914 3.416h-9.11Z" style={{ fill: "var(--spectrum-orange)" }} />
      <path d="M18.717 29.443h10.566l1.913 3.417H16.804Z" style={{ fill: "var(--spectrum-yellow)" }} />
      <path d="M16.076 34.16h15.848l1.913 3.417H14.163Z" style={{ fill: "var(--spectrum-green)" }} />
      <path d="M13.435 38.877h21.13l1.914 3.416H11.521Z" style={{ fill: "var(--spectrum-blue)" }} />
      <path d="M10.793 43.593h26.414l1.913 3.417H8.88Z" style={{ fill: "var(--spectrum-violet)" }} />
      <path d="M15.6 7.56H24v9.45ZM24 7.56h8.4L24 17.01Z" fill="currentColor" />
      <rect x="18.225" width="11.55" height="6.3" rx="1.68" fill="currentColor" />
    </svg>
  );
}
