import type { ReactNode } from "react";

const paths = {
  cloud: "M6 19a5 5 0 0 1-.8-9.93A7 7 0 0 1 18.6 8 5.5 5.5 0 0 1 18 19Z",
  wifi: "M3 9a14 14 0 0 1 18 0M6.5 12.5a8.5 8.5 0 0 1 11 0M10 16a3 3 0 0 1 4 0M12 19h.01",
  doorClosed: "M3 21h18M6 21V4h12v17M14.5 13h.01",
  doorOpen: "M3 21h3m8 0h7M6 21V4h12v17M6 4l8-2v21l-8-2m4-8h.01",
  snowflake:
    "M12 2v20M9 4l3 3 3-3M9 20l3-3 3 3M3.3 7l17.4 10M3.3 17l17.4-10M4.7 10.3l3-.8-.8-3m10.2 11-.8-3 3-.8M4.7 13.7l3 .8-.8 3M17.1 6.5l-.8 3 3 .8",
  flame:
    "M12 22a7 7 0 0 0 7-7c0-3-2-5-3.5-6.5.4 2-.6 3-1.5 3.5C15 7 12 4 10 2c.5 4-1.5 6-3.2 8.5A8.2 8.2 0 0 0 5 15a7 7 0 0 0 7 7Z",
};

/** Decorative glyphs; the surrounding fact or mode button supplies the name. */
export function PrinterGlyph({ name }: { name: keyof typeof paths }) {
  return (
    <PrinterSvg>
      <path d={paths[name]} />
    </PrinterSvg>
  );
}

export function BulbGlyph({ on }: { on: boolean }) {
  return (
    <PrinterSvg size={22} viewBox="0 0 16 16" strokeWidth={1.2}>
      <path d="M5.5 10.5a4 4 0 1 1 5 0V12h-5z" fill={on ? "var(--light-on)" : "none"} />
      <path d="M6 14h4" />
      {on && <path d="M8 .65v.7M1.7 2.9l.85.65m10.9 0 .85-.65M.75 7h.85m12.8 0h.85" />}
    </PrinterSvg>
  );
}

export function PrinterSvg({
  children,
  className,
  size = 16,
  viewBox = "0 0 24 24",
  strokeWidth = 2,
}: {
  children: ReactNode;
  className?: string;
  size?: number;
  viewBox?: string;
  strokeWidth?: number;
}) {
  return (
    <svg
      aria-hidden="true"
      className={className}
      width={size}
      height={size}
      viewBox={viewBox}
      fill="none"
      stroke="currentColor"
      strokeWidth={strokeWidth}
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      {children}
    </svg>
  );
}
