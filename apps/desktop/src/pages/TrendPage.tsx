import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  ChartLine,
  HardDrive,
  Minus,
  RefreshCw,
  TrendingDown,
  TrendingUp,
} from "lucide-react";
import { getScanTrends } from "@/shared/api/client";
import { EmptyState } from "@/shared/ui/EmptyState";
import {
  Alert,
  AlertBody,
  AlertDescription,
  AlertIcon,
  AlertTitle,
} from "@/shared/ui/alert";
import { Badge } from "@/shared/ui/badge";
import { Button } from "@/shared/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/shared/ui/card";
import { Skeleton } from "@/shared/ui/skeleton";
import {
  buildTrendSummary,
  formatDeltaRatio,
  formatShortDate,
  formatSignedBytes,
  type TrendAppChange,
} from "@/features/scan/trend";
import { monogram } from "@/features/scan/AppSelector";
import { toAppError } from "@/shared/lib/errors";
import { formatBytes, formatTimestamp } from "@/shared/lib/format";
import {
  listRowPadding,
  pageStack,
  sectionCount,
  sectionDescription,
  sectionHeading,
  sectionTitle,
} from "@/shared/lib/ui";
import type { AppError, ScanApp, ScanTrendEntry } from "@/entities/types";

interface TrendPageProps {
  apps: readonly ScanApp[];
  onGoOverview: () => void;
}

type TrendState =
  | { phase: "loading" }
  | { phase: "ready"; entries: ScanTrendEntry[] }
  | { phase: "error"; error: AppError };

const appChangeColumns =
  "grid-cols-[minmax(0,1fr)_96px_96px_124px] gap-x-3 max-[900px]:grid-cols-[minmax(0,1fr)_96px_124px]";
const recordColumns =
  "grid-cols-[minmax(0,1fr)_104px_104px_112px] gap-x-3 max-[760px]:grid-cols-[minmax(0,1fr)_112px]";

export function TrendPage({ apps, onGoOverview }: TrendPageProps) {
  const [state, setState] = useState<TrendState>({ phase: "loading" });
  const [reloadToken, setReloadToken] = useState(0);

  useEffect(() => {
    let cancelled = false;
    getScanTrends()
      .then((entries) => {
        if (!cancelled) setState({ phase: "ready", entries });
      })
      .catch((cause: unknown) => {
        if (!cancelled) setState({ phase: "error", error: toAppError(cause) });
      });
    return () => {
      cancelled = true;
    };
  }, [reloadToken]);

  const appNames = useMemo(
    () => new Map(apps.map((app) => [app.id, app.name])),
    [apps],
  );

  return (
    <div className={pageStack}>
      {state.phase === "loading" ? (
        <div role="status" aria-live="polite" className="flex flex-col gap-5">
          <span className="sr-only">正在读取扫描趋势…</span>
          <div className="grid grid-cols-3 gap-3 max-[760px]:grid-cols-1">
            <Skeleton className="h-[104px] rounded-lg" />
            <Skeleton className="h-[104px] rounded-lg" />
            <Skeleton className="h-[104px] rounded-lg" />
          </div>
          <Card className="gap-4 p-5" aria-hidden="true">
            <Skeleton className="h-4 w-32" />
            <Skeleton className="h-36 w-full" />
          </Card>
          <Card className="gap-0 overflow-hidden py-0" aria-hidden="true">
            <div className="flex flex-col gap-3 p-5">
              <Skeleton className="h-4 w-40" />
              <Skeleton className="h-4 w-full" />
            </div>
          </Card>
        </div>
      ) : null}

      {state.phase === "error" ? (
        <Alert variant="destructive" className="flex-wrap">
          <AlertIcon className="text-red">
            <AlertTriangle size={17} strokeWidth={1.9} aria-hidden="true" />
          </AlertIcon>
          <AlertBody>
            <AlertTitle>无法读取扫描趋势</AlertTitle>
            <AlertDescription>{state.error.message}</AlertDescription>
          </AlertBody>
          <Button
            variant="secondary"
            onClick={() => {
              setState({ phase: "loading" });
              setReloadToken((token) => token + 1);
            }}
          >
            <RefreshCw size={14} strokeWidth={2} aria-hidden="true" />
            重试
          </Button>
        </Alert>
      ) : null}

      {state.phase === "ready" && state.entries.length === 0 ? (
        <EmptyState
          icon={ChartLine}
          title="还没有扫描趋势"
          description="在「空间检查」完成一次只读扫描后，这里会记录总占用与各应用占用的摘要；再扫描一次即可看到变化。"
          actionLabel="去空间检查"
          onAction={onGoOverview}
        />
      ) : null}

      {state.phase === "ready" && state.entries.length > 0 ? (
        <TrendContent entries={state.entries} appNames={appNames} />
      ) : null}
    </div>
  );
}

interface TrendContentProps {
  entries: ScanTrendEntry[];
  appNames: ReadonlyMap<string, string>;
}

function TrendContent({ entries, appNames }: TrendContentProps) {
  const summary = useMemo(() => buildTrendSummary(entries), [entries]);
  const { recent, latest, previous, totalDelta, totalDeltaRatio } = summary;
  if (!latest) return null;

  return (
    <>
      <section
        className="grid grid-cols-3 gap-3 max-[760px]:grid-cols-1"
        aria-label="扫描趋势汇总"
      >
        <Card className="gap-3 bg-surface-lilac">
          <CardHeader className="flex-row items-start justify-between gap-3">
            <div className="flex min-w-0 flex-col gap-1">
              <CardTitle className="tabular-nums">
                {formatBytes(latest.totalBytes)}
              </CardTitle>
              <CardDescription>最新总占用</CardDescription>
            </div>
            <span
              className="inline-flex size-9 shrink-0 items-center justify-center rounded-[11px] bg-bg-cell text-accent-text shadow-card"
              aria-hidden="true"
            >
              <HardDrive size={17} strokeWidth={1.8} />
            </span>
          </CardHeader>
          <CardContent className="text-footnote text-label-2 tabular-nums">
            可清理 {formatBytes(latest.cleanableBytes)} · 建议保留{" "}
            {formatBytes(latest.retainedBytes)}
          </CardContent>
        </Card>

        <Card className="gap-3 bg-surface-peach">
          <CardHeader className="flex-row items-start justify-between gap-3">
            <div className="flex min-w-0 flex-col gap-1">
              {totalDelta === null ? (
                <CardTitle>首次记录</CardTitle>
              ) : (
                <DeltaFigure delta={totalDelta} prominent />
              )}
              <CardDescription>较上次变化</CardDescription>
            </div>
            <span
              className="inline-flex size-9 shrink-0 items-center justify-center rounded-[11px] bg-bg-cell text-risk-review shadow-card"
              aria-hidden="true"
            >
              {totalDelta === null ? (
                <Minus size={17} strokeWidth={2} />
              ) : totalDelta >= 0 ? (
                <TrendingUp size={17} strokeWidth={2} />
              ) : (
                <TrendingDown size={17} strokeWidth={2} />
              )}
            </span>
          </CardHeader>
          <CardContent className="text-footnote text-label-2 tabular-nums">
            {totalDelta === null
              ? "再扫描一次即可看到增减"
              : `较上次 ${totalDeltaRatio === null ? "无可比基数" : formatDeltaRatio(totalDeltaRatio)}`}
          </CardContent>
        </Card>

        <Card className="gap-3 bg-surface-sky">
          <CardHeader className="flex-row items-start justify-between gap-3">
            <div className="flex min-w-0 flex-col gap-1">
              <CardTitle className="tabular-nums">
                {entries.length.toLocaleString("zh-CN")} 次
              </CardTitle>
              <CardDescription>已记录的扫描</CardDescription>
            </div>
            <span
              className="inline-flex size-9 shrink-0 items-center justify-center rounded-[11px] bg-bg-cell text-chart-5 shadow-card"
              aria-hidden="true"
            >
              <ChartLine size={17} strokeWidth={1.8} />
            </span>
          </CardHeader>
          <CardContent className="text-footnote text-label-2">
            {entries.length > recent.length
              ? `图中展示最近 ${recent.length} 次`
              : "只统计已完成且未取消的扫描"}
          </CardContent>
        </Card>
      </section>

      <section
        className="flex flex-col gap-[10px]"
        aria-labelledby="trend-total-heading"
      >
        <div className={sectionHeading}>
          <div>
            <h2 id="trend-total-heading" className={sectionTitle}>
              总占用变化
            </h2>
            <p className={sectionDescription}>
              最近 {recent.length}{" "}
              次扫描；柱高为可清理项与建议保留项的实际占用之和
            </p>
          </div>
          <span className={sectionCount}>
            {formatBytes(recent[0].totalBytes)} →{" "}
            {formatBytes(latest.totalBytes)}
          </span>
        </div>

        <Card className="gap-0 p-5">
          <div
            role="img"
            aria-label={`总占用变化：从 ${formatBytes(recent[0].totalBytes)} 到 ${formatBytes(latest.totalBytes)}，共 ${recent.length} 次扫描。`}
            className="flex items-end gap-2 pt-2"
          >
            {recent.map((entry, index) => {
              const isLatest = index === recent.length - 1;
              const heightPercent =
                summary.maxTotalBytes > 0
                  ? Math.max(
                      4,
                      (entry.totalBytes / summary.maxTotalBytes) * 100,
                    )
                  : 4;
              return (
                <div
                  key={entry.id}
                  className="flex min-w-0 flex-1 flex-col items-center gap-[6px]"
                >
                  <div className="flex h-[148px] w-full items-end justify-center">
                    <span
                      title={`${formatTimestamp(entry.finishedAt)} · ${formatBytes(entry.totalBytes)}`}
                      className={`block w-full max-w-[34px] rounded-t-[6px] transition-[filter] duration-[140ms] ease-out hover:brightness-95 ${
                        isLatest
                          ? "bg-linear-to-t from-accent to-chart-5"
                          : "bg-accent/30"
                      }`}
                      style={{ height: `${heightPercent}%` }}
                    />
                  </div>
                  <span
                    className={`max-w-full truncate text-footnote tabular-nums ${
                      isLatest ? "font-semibold text-label" : "text-label-2"
                    }`}
                  >
                    {formatShortDate(entry.finishedAt) || "—"}
                  </span>
                </div>
              );
            })}
          </div>
        </Card>
      </section>

      <section
        className="flex flex-col gap-[10px]"
        aria-labelledby="trend-apps-heading"
      >
        <div className={sectionHeading}>
          <div>
            <h2 id="trend-apps-heading" className={sectionTitle}>
              应用占用变化
            </h2>
            <p className={sectionDescription}>
              {previous
                ? "最近两次扫描对比，按增减量从大到小"
                : "再完成一次扫描后即可看到增减对比；下面先列出本次各应用占用"}
            </p>
          </div>
          <span className={sectionCount}>
            {summary.appChanges.length} 个应用
          </span>
        </div>

        <Card className="gap-0 overflow-hidden py-0">
          <div
            className={`grid ${appChangeColumns} items-center border-b border-separator bg-surface-lilac ${listRowPadding} text-body font-semibold text-label-2`}
            aria-hidden="true"
          >
            <div className="min-w-0 truncate">应用</div>
            <div className="max-[900px]:hidden">迷你趋势</div>
            <div className="text-right">当前占用</div>
            <div className="text-right">较上次</div>
          </div>

          {summary.appChanges.length === 0 ? (
            <p className="px-5 py-6 text-body text-label-2">
              最近这次扫描没有记录到应用占用。
            </p>
          ) : (
            <ul
              className="m-0 list-none divide-y divide-separator p-0"
              aria-label="应用占用变化列表"
            >
              {summary.appChanges.map((change) => (
                <AppChangeRow
                  key={change.appId}
                  change={change}
                  appName={appNames.get(change.appId) ?? change.appId}
                />
              ))}
            </ul>
          )}
        </Card>
      </section>

      <section
        className="flex flex-col gap-[10px]"
        aria-labelledby="trend-records-heading"
      >
        <div className={sectionHeading}>
          <div>
            <h2 id="trend-records-heading" className={sectionTitle}>
              扫描记录
            </h2>
            <p className={sectionDescription}>
              最新在前，列出最近 {recent.length} 次扫描的摘要
            </p>
          </div>
          <span className={sectionCount}>{recent.length} 条</span>
        </div>

        <Card className="gap-0 overflow-hidden py-0">
          <div
            className={`grid ${recordColumns} items-center border-b border-separator bg-surface-lilac ${listRowPadding} text-body font-semibold text-label-2`}
            aria-hidden="true"
          >
            <div className="min-w-0 truncate">时间</div>
            <div className="text-right max-[760px]:hidden">可清理</div>
            <div className="text-right max-[760px]:hidden">建议保留</div>
            <div className="text-right">总占用</div>
          </div>
          <ol
            className="m-0 list-none divide-y divide-separator p-0"
            aria-label="扫描记录列表"
          >
            {[...recent].reverse().map((entry, index) => {
              const isLatest = index === 0;
              return (
                <li
                  key={entry.id}
                  className={`grid ${recordColumns} items-center transition-colors duration-[140ms] ease-out hover:bg-surface-lilac ${listRowPadding}`}
                >
                  <span className="flex min-w-0 items-center gap-2">
                    <span className="truncate text-body tabular-nums">
                      {formatTimestamp(entry.finishedAt)}
                    </span>
                    {isLatest ? <Badge variant="default">最新</Badge> : null}
                  </span>
                  <span className="text-right text-body text-label-2 tabular-nums max-[760px]:hidden">
                    {formatBytes(entry.cleanableBytes)}
                  </span>
                  <span className="text-right text-body text-label-2 tabular-nums max-[760px]:hidden">
                    {formatBytes(entry.retainedBytes)}
                  </span>
                  <span className="text-right text-body font-semibold tabular-nums">
                    {formatBytes(entry.totalBytes)}
                  </span>
                </li>
              );
            })}
          </ol>
        </Card>
      </section>
    </>
  );
}

interface AppChangeRowProps {
  change: TrendAppChange;
  appName: string;
}

function AppChangeRow({ change, appName }: AppChangeRowProps) {
  const ratio =
    change.previousBytes !== null &&
    change.previousBytes > 0 &&
    change.delta !== null &&
    change.delta !== 0
      ? formatDeltaRatio(change.delta / change.previousBytes)
      : null;
  const hint =
    change.delta === null
      ? "首次记录"
      : change.delta === 0
        ? change.bytes === 0
          ? "本次未出现"
          : "与上次持平"
        : change.previousBytes === 0
          ? "上次未记录"
          : ratio;

  return (
    <li
      className={`grid ${appChangeColumns} items-center transition-colors duration-[140ms] ease-out hover:bg-surface-lilac ${listRowPadding}`}
    >
      <span className="flex min-w-0 items-center gap-2.5">
        <span
          className="inline-flex size-8 shrink-0 items-center justify-center rounded-[10px] bg-macaron-lilac text-subhead leading-none font-bold text-accent-text"
          aria-hidden="true"
        >
          {monogram(appName)}
        </span>
        <span className="flex min-w-0 flex-1 flex-col gap-[2px]">
          <span className="truncate text-body font-semibold" title={appName}>
            {appName}
          </span>
          <span className="truncate text-footnote text-label-2">
            {change.appId}
          </span>
        </span>
      </span>
      <span className="flex max-[900px]:hidden" aria-hidden="true">
        <Sparkline series={change.series} />
      </span>
      <span className="text-right text-body whitespace-nowrap tabular-nums">
        {formatBytes(change.bytes)}
      </span>
      <span className="flex min-w-0 flex-col items-end gap-[2px]">
        {change.delta === null ? (
          <span className="text-body text-label-2">首次记录</span>
        ) : change.delta === 0 ? (
          <span className="inline-flex items-center gap-[4px] text-body whitespace-nowrap text-label-2">
            <Minus size={14} strokeWidth={2} aria-hidden="true" />
            {change.bytes === 0 ? "本次未出现" : "持平"}
          </span>
        ) : (
          <span
            className={`inline-flex items-center gap-[4px] text-body font-semibold whitespace-nowrap tabular-nums ${
              change.delta > 0 ? "text-risk-review" : "text-risk-safe"
            }`}
          >
            {change.delta > 0 ? (
              <TrendingUp size={14} strokeWidth={2} aria-hidden="true" />
            ) : (
              <TrendingDown size={14} strokeWidth={2} aria-hidden="true" />
            )}
            {formatSignedBytes(change.delta)}
          </span>
        )}
        {hint && change.delta !== null && change.delta !== 0 ? (
          <span className="text-footnote text-label-2 tabular-nums">
            {hint}
          </span>
        ) : null}
      </span>
    </li>
  );
}

interface DeltaFigureProps {
  delta: number;
  prominent?: boolean;
}

function DeltaFigure({ delta, prominent = false }: DeltaFigureProps) {
  const tone =
    delta === 0
      ? "text-label-2"
      : delta > 0
        ? "text-risk-review"
        : "text-risk-safe";
  const Icon = delta === 0 ? Minus : delta > 0 ? TrendingUp : TrendingDown;
  return (
    <span
      className={`flex items-center gap-[6px] ${tone} ${
        prominent
          ? "text-title-2 font-semibold tracking-[-0.015em]"
          : "text-body"
      }`}
    >
      <Icon
        className="shrink-0"
        size={prominent ? 18 : 14}
        strokeWidth={2}
        aria-hidden="true"
      />
      <span className="whitespace-nowrap tabular-nums">
        {formatSignedBytes(delta)}
      </span>
    </span>
  );
}

function Sparkline({ series }: { series: number[] }) {
  if (series.length === 0) return null;
  const max = Math.max(...series, 1);
  const step = series.length > 1 ? 92 / (series.length - 1) : 0;
  const points = series.map((value, index) => {
    const x = series.length > 1 ? 2 + index * step : 48;
    const y = 26 - (value / max) * 22;
    return { x, y };
  });

  return (
    <svg
      viewBox="0 0 96 28"
      className="h-7 w-24 overflow-visible text-accent"
      aria-hidden="true"
    >
      {points.length > 1 ? (
        <polyline
          points={points.map((point) => `${point.x},${point.y}`).join(" ")}
          fill="none"
          stroke="currentColor"
          strokeWidth="1.5"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      ) : null}
      <circle
        cx={points[points.length - 1].x}
        cy={points[points.length - 1].y}
        r="2"
        fill="currentColor"
      />
    </svg>
  );
}
