import type { Drawing } from "./printers";

/** Our own drawings of a machine. They carry no maker's mark. */
export function Machine({ drawing, size = 88 }: { drawing: Drawing; size?: number }) {
  const height = Math.round((size * 66) / 88);
  return (
    <svg
      className="machine"
      width={size}
      height={height}
      viewBox="0 0 88 66"
      fill="none"
      aria-hidden="true"
      data-drawing={drawing}
    >
      {drawing === "toolchanger" ? <Toolchanger /> : <Single />}
    </svg>
  );
}

function Toolchanger() {
  return (
    <>
      <rect x="17.875" y="5.5" width="52.25" height="55" rx="4.125" fill="#36312E" />
      <rect x="22.55" y="11" width="42.9" height="44.55" rx="1.1" stroke="#BE8058" strokeWidth="1.1" />
      {[32.45, 39.05, 45.65, 52.25].map((x) => (
        <rect key={x} x={x} y="17.875" width="3.3" height="3.3" fill="#BE8058" />
      ))}
      <path d="M28.325 46.75H59.675" stroke="#BE8058" strokeWidth="1.1" strokeLinecap="square" />
    </>
  );
}

function Single() {
  return (
    <>
      <rect x="12.75" y="9.75" width="62.5" height="46.5" rx="5.25" fill="#E8E2D8" stroke="#9E4524" strokeWidth="1.5" />
      <rect x="39" y="18" width="10" height="10" rx="2" fill="#9E4524" />
      <rect x="26" y="44" width="36" height="2" rx="1" fill="#9E4524" />
    </>
  );
}
