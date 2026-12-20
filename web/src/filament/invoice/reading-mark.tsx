import "./reading-mark.css";

/** The logo's colour bands, bottom first: the order they print in. */
const bands = [
  { d: "M10.793 43.593h26.414l1.913 3.417H8.88Z", fill: "#8e4ec6" },
  { d: "M13.435 38.877h21.13l1.914 3.416H11.521Z", fill: "#0090ff" },
  { d: "M16.076 34.16h15.848l1.913 3.417H14.163Z", fill: "#30a46c" },
  { d: "M18.717 29.443h10.566l1.913 3.417H16.804Z", fill: "#ffc53d" },
  { d: "M21.359 24.727h5.282l1.914 3.416h-9.11Z", fill: "#f76b15" },
  { d: "M24 20.01 25.913 23.427h-3.826Z", fill: "#e5484d" },
];

/**
 * The Prism3D mark printing itself while a model reads (Figma 1041:37488, key frames 1041:37565):
 * the bands appear bottom-up as the nozzle rises, hold, clear, and print again. With reduced motion
 * it is the still logo. It shows that the read goes on, not how far it has got.
 */
export function ReadingMark({ labelledBy }: { labelledBy: string }) {
  return (
    <div className="reading-mark" role="progressbar" aria-labelledby={labelledBy}>
      <svg viewBox="0 0 48 49" width="48" height="48" aria-hidden="true">
        {bands.map((band, layer) => (
          <path key={band.fill} className={`reading-band layer-${layer}`} d={band.d} fill={band.fill} />
        ))}
        <g className="reading-nozzle">
          <path d="M15.6 7.56H24v9.45ZM24 7.56h8.4L24 17.01Z" />
          <rect x="18.225" width="11.55" height="6.3" rx="1.68" />
        </g>
      </svg>
    </div>
  );
}
