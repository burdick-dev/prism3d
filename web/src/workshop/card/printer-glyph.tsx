const paths = {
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
    <svg
      aria-hidden="true"
      width="16"
      height="16"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d={paths[name]} />
    </svg>
  );
}
