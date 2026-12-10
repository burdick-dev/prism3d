import { type PointerEvent, useLayoutEffect, useRef, useState } from "react";
import { gaps, type History, type Point, runs, stamp, tick, ticks } from "../data/history";

const HEIGHT = 128;
/** The plot's left edge, after the y labels, and its bottom, above the x labels. */
const LEFT = 38;
const TOP = 8;
const BOTTOM = 110;

/**
 * The graph (Figma, History): the reading as a solid line, its target as a dashed step line, one
 * axis with three or four ticks, the start, middle and "now" along the bottom, and a band over each
 * stretch with no readings. Hover or touch shows the reading at that time. A table lists the
 * samples for screen readers.
 */
export function HistoryChart({ history, unit, name }: { history: History; unit: "°" | "%"; name: string }) {
  const frame = useRef<HTMLDivElement>(null);
  const width = useWidth(frame);
  const [hover, setHover] = useState<Point | null>(null);
  const percent = unit === "%";
  const values = history.points.flatMap((point) => [point.value, point.target]).filter((v): v is number => v != null);
  const axis = ticks(values, percent);
  const low = axis[0] ?? 0;
  const high = axis[axis.length - 1] ?? 100;
  const span = Math.max(1, history.to - history.from);
  const x = (at: number) => LEFT + ((at - history.from) / span) * (width - LEFT);
  const y = (value: number) => BOTTOM - ((value - low) / Math.max(1, high - low)) * (BOTTOM - TOP);
  const shown = history.points.filter((point) => point.value != null);

  function pick(event: PointerEvent<SVGRectElement>) {
    const box = event.currentTarget.getBoundingClientRect();
    const at = history.from + ((event.clientX - box.left) / Math.max(1, box.width)) * span;
    let best: Point | null = null;
    for (const point of shown) if (!best || Math.abs(point.at - at) < Math.abs(best.at - at)) best = point;
    setHover(best);
  }

  const middle = history.from + span / 2;
  return (
    <div className="history-chart" ref={frame}>
      <svg width={width} height={HEIGHT} aria-hidden="true">
        {axis.map((tick) => (
          <g key={tick}>
            <line className="grid" x1={LEFT} x2={width} y1={y(tick)} y2={y(tick)} />
            <text className="y" x={LEFT - 6} y={y(tick)} dy="0.35em" textAnchor="end">
              {tick}
              {unit}
            </text>
          </g>
        ))}
        <NoReadings
          bands={gaps(history.points, history.to).map(([from, to]) => [x(from), x(to)])}
          middle={(LEFT + width) / 2}
        />
        {runs(history.points.map((point) => ({ ...point, value: point.target ?? null }))).map((run) => (
          <path key={`t${run[0]?.at}`} className="target" d={stepPath(run, x, y)} />
        ))}
        {runs(history.points).map((run) =>
          run.length === 1 && run[0] ? (
            <circle key={`v${run[0].at}`} className="lone" cx={x(run[0].at)} cy={y(run[0].value ?? 0)} r={2} />
          ) : (
            <path key={`v${run[0]?.at}`} className="reading" d={percent ? stepPath(run, x, y) : linePath(run, x, y)} />
          ),
        )}
        <text className="x" x={LEFT} y={HEIGHT - 2}>
          {tick(history.from, span)}
        </text>
        <text className="x" x={(LEFT + width) / 2} y={HEIGHT - 2} textAnchor="middle">
          {tick(middle, span)}
        </text>
        <text className="x" x={width} y={HEIGHT - 2} textAnchor="end">
          now
        </text>
        {hover?.value != null ? (
          <g className="hover">
            <line x1={x(hover.at)} x2={x(hover.at)} y1={0} y2={BOTTOM} />
            <circle cx={x(hover.at)} cy={y(hover.value)} r={5} />
          </g>
        ) : null}
        <rect
          className="hit"
          x={LEFT}
          y={0}
          width={Math.max(0, width - LEFT)}
          height={BOTTOM}
          onPointerMove={pick}
          onPointerDown={pick}
          onPointerLeave={() => setHover(null)}
        />
      </svg>
      {hover?.value != null ? (
        <div
          className={[
            "history-tip",
            x(hover.at) > (LEFT + width) / 2 ? "left" : "",
            y(hover.value) > BOTTOM / 2 ? "above" : "",
          ]
            .join(" ")
            .trim()}
          style={{ left: x(hover.at), top: y(hover.value) }}
          aria-hidden="true"
        >
          <small>{stamp(hover.at, span)}</small>
          <strong>
            {format(hover.value, unit)}
            {hover.target != null ? ` · target ${format(hover.target, unit)}` : ""}
          </strong>
        </div>
      ) : null}
      <SampleTable history={history} unit={unit} name={name} span={span} />
    </div>
  );
}

/**
 * A band over each stretch with no readings, at least 4px wide. The widest is labelled "No
 * readings", on whichever side has room.
 */
function NoReadings({ bands, middle }: { bands: number[][]; middle: number }) {
  const widest = bands.reduce<number[] | null>(
    (best, band) => (!best || (band[1] ?? 0) - (band[0] ?? 0) > (best[1] ?? 0) - (best[0] ?? 0) ? band : best),
    null,
  );
  return (
    <g className="restart">
      {bands.map(([from = 0, to = 0]) => (
        <rect key={from} x={Math.min(from, (from + to) / 2 - 2)} y={0} width={Math.max(4, to - from)} height={BOTTOM} />
      ))}
      {widest ? <BandLabel x={((widest[0] ?? 0) + (widest[1] ?? 0)) / 2} middle={middle} /> : null}
    </g>
  );
}

function BandLabel({ x, middle }: { x: number; middle: number }) {
  const left = x > middle;
  return (
    <text x={left ? x - 6 : x + 6} y={TOP + 6} textAnchor={left ? "end" : "start"}>
      No readings
    </text>
  );
}

function SampleTable({ history, unit, name, span }: { history: History; unit: "°" | "%"; name: string; span: number }) {
  const targets = history.points.some((point) => point.target != null);
  // A table's caption is laid out outside the table's own box, so the wrapper hides both.
  return (
    <div className="visually-hidden">
      <table>
        <caption>{`${name} history`}</caption>
        <thead>
          <tr>
            <th scope="col">Time</th>
            <th scope="col">{name}</th>
            {targets ? <th scope="col">Target</th> : null}
          </tr>
        </thead>
        <tbody>
          {history.points
            .filter((point) => point.value != null)
            .map((point) => (
              <tr key={point.at}>
                <th scope="row">{stamp(point.at, span)}</th>
                <td>{format(point.value ?? 0, unit)}</td>
                {targets ? <td>{point.target == null ? "None" : format(point.target, unit)}</td> : null}
              </tr>
            ))}
        </tbody>
      </table>
    </div>
  );
}

export function format(value: number, unit: "°" | "%") {
  return unit === "%" ? `${Math.round(value)}%` : `${Math.round(value * 10) / 10}°`;
}

type Scale = (value: number) => number;

function linePath(run: Point[], x: Scale, y: Scale) {
  return run.map((point, index) => `${index === 0 ? "M" : "L"}${x(point.at)},${y(point.value ?? 0)}`).join("");
}

/** Holds each value until the next one, as a setting does. */
function stepPath(run: Point[], x: Scale, y: Scale) {
  return run
    .map((point, index) =>
      index === 0 ? `M${x(point.at)},${y(point.value ?? 0)}` : `H${x(point.at)}V${y(point.value ?? 0)}`,
    )
    .join("");
}

/** The chart's width in pixels, so its text stays its own size on a phone's wider sheet. */
function useWidth(frame: React.RefObject<HTMLDivElement | null>) {
  const [width, setWidth] = useState(300);
  useLayoutEffect(() => {
    const element = frame.current;
    if (!element) return;
    const measure = () => {
      if (element.clientWidth > 0) setWidth(element.clientWidth);
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [frame]);
  return width;
}
