import { useMemo, useRef, useState, type PointerEvent } from "react";
import { formatBytes } from "@/shared/lib/format";
import type { ScanApp, ScanGroup } from "@/entities/types";
import {
  buildDonutArcs,
  buildDonutSlices,
  formatShare,
  getDonutLiftGeometry,
} from "./donut";

interface SizeDonutProps {
  groups: ScanGroup[];
  apps: readonly ScanApp[];
  totalAllocatedBytes: number;
}

interface DonutHover {
  key: string;
  x: number;
  y: number;
}

const VIEW_SIZE = 168;
const RADIUS = 62;
const STROKE_WIDTH = 24;
const SLICE_OVERLAP = 0.75;
const LIFT = 5;
const LIFT_GEOMETRY = getDonutLiftGeometry(RADIUS, STROKE_WIDTH, LIFT);
const TOOLTIP_HALF_WIDTH = 66;

export function SizeDonut({
  groups,
  apps,
  totalAllocatedBytes,
}: SizeDonutProps) {
  const slices = useMemo(() => buildDonutSlices(groups, apps), [groups, apps]);
  const arcs = useMemo(
    () =>
      buildDonutArcs(slices, {
        center: VIEW_SIZE / 2,
        radius: RADIUS,
        overlap: SLICE_OVERLAP,
      }),
    [slices],
  );
  const containerRef = useRef<HTMLDivElement>(null);
  const [hover, setHover] = useState<DonutHover | null>(null);
  const activeSlice = hover
    ? slices.find((slice) => slice.key === hover.key)
    : undefined;
  const activeKey = activeSlice?.key ?? null;
  const summary = slices
    .map(
      (slice) =>
        `${slice.label} ${formatBytes(slice.bytes)}，占 ${formatShare(slice.share)}`,
    )
    .join("；");

  function handleHover(key: string, event: PointerEvent<SVGPathElement>) {
    const bounds = containerRef.current?.getBoundingClientRect();
    if (!bounds) return;
    setHover({
      key,
      x: event.clientX - bounds.left,
      y: event.clientY - bounds.top,
    });
  }

  const tooltipLeft = hover
    ? Math.min(
        Math.max(hover.x, TOOLTIP_HALF_WIDTH),
        VIEW_SIZE - TOOLTIP_HALF_WIDTH,
      )
    : 0;
  const tooltipBelow = hover ? hover.y < 72 : false;

  return (
    <figure className="flex flex-wrap items-center gap-x-8 gap-y-5">
      <div ref={containerRef} className="relative size-[168px] shrink-0">
        <svg
          viewBox={`0 0 ${VIEW_SIZE} ${VIEW_SIZE}`}
          className="size-full overflow-visible"
          role="img"
          aria-label={
            slices.length > 0
              ? `按 Agent 应用的空间分布：${summary}`
              : "暂无空间分布数据"
          }
        >
          <circle
            cx={VIEW_SIZE / 2}
            cy={VIEW_SIZE / 2}
            r={RADIUS}
            fill="none"
            stroke="currentColor"
            strokeWidth={STROKE_WIDTH}
            className="text-fill-2"
          />
          <g>
            {arcs.map((arc) => {
              const isActive = activeKey === arc.slice.key;
              return (
                <path
                  key={arc.slice.key}
                  d={arc.path}
                  fill="none"
                  stroke="currentColor"
                  strokeLinecap="butt"
                  className={`${arc.slice.colorClass} transition-[transform,stroke-width,opacity] duration-150 ease-standard`}
                  style={{
                    strokeWidth: isActive
                      ? LIFT_GEOMETRY.strokeWidth
                      : STROKE_WIDTH,
                    transform: `scale(${isActive ? LIFT_GEOMETRY.scale : 1})`,
                    transformBox: "view-box",
                    transformOrigin: `${VIEW_SIZE / 2}px ${VIEW_SIZE / 2}px`,
                    opacity: activeKey !== null && !isActive ? 0.4 : 1,
                    filter: isActive
                      ? "drop-shadow(0 2px 4px var(--color-overlay))"
                      : undefined,
                    pointerEvents: "none",
                  }}
                />
              );
            })}
          </g>
          <g onPointerLeave={() => setHover(null)}>
            {arcs.map(({ slice, path }) => (
              <path
                key={slice.key}
                d={path}
                fill="none"
                stroke="transparent"
                strokeWidth={STROKE_WIDTH}
                strokeLinecap="butt"
                style={{ pointerEvents: "stroke" }}
                onPointerEnter={(event) => handleHover(slice.key, event)}
                onPointerMove={(event) => handleHover(slice.key, event)}
                aria-hidden="true"
              />
            ))}
          </g>
        </svg>
        <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center gap-[2px]">
          <span className="text-footnote text-label-2">总占用</span>
          <strong className="text-headline font-semibold tabular-nums">
            {formatBytes(totalAllocatedBytes)}
          </strong>
        </div>
        {hover && activeSlice ? (
          <div
            className="pointer-events-none absolute z-10 flex w-max max-w-[132px] flex-col gap-[1px] rounded-md border border-separator bg-bg-cell px-2 py-[5px] shadow-float"
            style={{
              left: tooltipLeft,
              top: hover.y,
              transform: tooltipBelow
                ? "translate(-50%, 12px)"
                : "translate(-50%, calc(-100% - 12px))",
            }}
            aria-hidden="true"
          >
            <span className="flex min-w-0 items-center gap-[5px] text-footnote text-label-2">
              <span
                className={`size-2 shrink-0 rounded-[2px] ${activeSlice.swatchClass}`}
              />
              <span className="min-w-0 truncate">{activeSlice.label}</span>
            </span>
            <span className="text-subhead font-semibold whitespace-nowrap text-label tabular-nums">
              {formatBytes(activeSlice.bytes)} ·{" "}
              {formatShare(activeSlice.share)}
            </span>
          </div>
        ) : null}
      </div>

      <figcaption className="min-w-[240px] flex-1">
        {slices.length > 0 ? (
          <ul
            className="grid grid-cols-[repeat(auto-fill,minmax(220px,1fr))] gap-x-8 gap-y-2"
            aria-label="Agent 应用占用图例"
          >
            {slices.map((slice) => (
              <li
                key={slice.key}
                className="flex min-w-0 items-center gap-2 rounded-sm px-2 py-1 text-body transition-colors duration-[140ms] ease-out hover:bg-surface-lilac"
              >
                <span
                  className={`size-2.5 shrink-0 rounded-[3px] ${slice.swatchClass}`}
                  aria-hidden="true"
                />
                <span className="min-w-0 flex-1 truncate" title={slice.label}>
                  {slice.label}
                </span>
                <span className="w-[76px] shrink-0 text-right whitespace-nowrap tabular-nums">
                  {formatBytes(slice.bytes)}
                </span>
                <span className="w-[44px] shrink-0 text-right text-subhead whitespace-nowrap text-label-2 tabular-nums">
                  {formatShare(slice.share)}
                </span>
              </li>
            ))}
          </ul>
        ) : null}
      </figcaption>
    </figure>
  );
}
