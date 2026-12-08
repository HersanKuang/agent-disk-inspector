import { useEffect, useState } from "react";
import {
  AlertTriangle,
  ChevronDown,
  ChevronRight,
  CircleCheck,
  History,
  RefreshCw,
  Trash2,
} from "lucide-react";
import { getCleanupHistory } from "@/shared/api/client";
import { EmptyState } from "@/shared/ui/EmptyState";
import {
  Alert,
  AlertBody,
  AlertDescription,
  AlertIcon,
  AlertTitle,
} from "@/shared/ui/alert";
import { Button } from "@/shared/ui/button";
import { Card, CardDescription, CardHeader, CardTitle } from "@/shared/ui/card";
import { Skeleton } from "@/shared/ui/skeleton";
import {
  formatHistoryClock,
  groupCleanupHistoryByDay,
  summarizeCleanupHistory,
} from "@/features/cleanup/history";
import { toAppError } from "@/shared/lib/errors";
import { formatBytes } from "@/shared/lib/format";
import {
  listRowPadding,
  pageStackNarrow,
  sectionCount,
  sectionHeading,
  sectionTitle,
} from "@/shared/lib/ui";
import type { AppError, CleanupHistoryEntry } from "@/entities/types";

interface HistoryPageProps {
  onGoOverview: () => void;
}

type HistoryState =
  | { phase: "loading" }
  | { phase: "ready"; entries: CleanupHistoryEntry[] }
  | { phase: "error"; error: AppError };

export function HistoryPage({ onGoOverview }: HistoryPageProps) {
  const [state, setState] = useState<HistoryState>({ phase: "loading" });
  const [reloadToken, setReloadToken] = useState(0);
  const [expandedIds, setExpandedIds] = useState<ReadonlySet<string>>(
    () => new Set(),
  );

  useEffect(() => {
    let cancelled = false;
    getCleanupHistory()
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

  const toggleExpanded = (entryId: string) => {
    setExpandedIds((previous) => {
      const next = new Set(previous);
      if (next.has(entryId)) next.delete(entryId);
      else next.add(entryId);
      return next;
    });
  };

  return (
    <div className={pageStackNarrow}>
      {state.phase === "loading" ? (
        <div role="status" aria-live="polite" className="flex flex-col gap-5">
          <span className="sr-only">正在读取清理记录…</span>
          <div className="grid grid-cols-3 gap-3 max-[760px]:grid-cols-1">
            <Skeleton className="h-[76px] rounded-lg" />
            <Skeleton className="h-[76px] rounded-lg" />
            <Skeleton className="h-[76px] rounded-lg" />
          </div>
          <Card className="gap-0 overflow-hidden py-0" aria-hidden="true">
            <div className="flex flex-col gap-3 p-5">
              <Skeleton className="h-4 w-40" />
              <Skeleton className="h-4 w-full" />
              <Skeleton className="h-4 w-3/4" />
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
            <AlertTitle>无法读取清理记录</AlertTitle>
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
          icon={History}
          title="还没有清理记录"
          description="在「空间检查」完成只读扫描，勾选要清理的项目并移入废纸篓后，这里会保存本机记录。"
          actionLabel="去空间检查"
          onAction={onGoOverview}
        />
      ) : null}

      {state.phase === "ready" && state.entries.length > 0 ? (
        <HistoryContent
          entries={state.entries}
          expandedIds={expandedIds}
          onToggle={toggleExpanded}
        />
      ) : null}
    </div>
  );
}

interface HistoryContentProps {
  entries: CleanupHistoryEntry[];
  expandedIds: ReadonlySet<string>;
  onToggle: (entryId: string) => void;
}

function HistoryContent({
  entries,
  expandedIds,
  onToggle,
}: HistoryContentProps) {
  const summary = summarizeCleanupHistory(entries);
  const groups = groupCleanupHistoryByDay(entries);

  return (
    <>
      <section
        className="grid grid-cols-3 gap-3 max-[760px]:grid-cols-1"
        aria-label="清理记录汇总"
      >
        <Card className="gap-0 bg-surface-mint">
          <CardHeader className="flex-row items-start justify-between gap-3">
            <div className="flex min-w-0 flex-col gap-1">
              <CardTitle className="tabular-nums">
                {formatBytes(summary.totalMovedBytes)}
              </CardTitle>
              <CardDescription>累计移入废纸篓</CardDescription>
            </div>
            <span
              className="inline-flex size-9 shrink-0 items-center justify-center rounded-[11px] bg-bg-cell text-risk-safe shadow-card"
              aria-hidden="true"
            >
              <Trash2 size={17} strokeWidth={1.8} />
            </span>
          </CardHeader>
        </Card>
        <Card className="gap-0 bg-surface-pink">
          <CardHeader className="flex-row items-start justify-between gap-3">
            <div className="flex min-w-0 flex-col gap-1">
              <CardTitle className="tabular-nums">
                {summary.movedItemCount.toLocaleString("zh-CN")} 项
              </CardTitle>
              <CardDescription>已移入废纸篓</CardDescription>
            </div>
            <span
              className="inline-flex size-9 shrink-0 items-center justify-center rounded-[11px] bg-bg-cell text-risk-safe shadow-card"
              aria-hidden="true"
            >
              <CircleCheck size={17} strokeWidth={1.8} />
            </span>
          </CardHeader>
        </Card>
        <Card className="gap-0 bg-surface-lilac">
          <CardHeader className="flex-row items-start justify-between gap-3">
            <div className="flex min-w-0 flex-col gap-1">
              <CardTitle className="tabular-nums">
                {summary.batchCount.toLocaleString("zh-CN")} 次
              </CardTitle>
              <CardDescription>清理批次</CardDescription>
            </div>
            <span
              className="inline-flex size-9 shrink-0 items-center justify-center rounded-[11px] bg-bg-cell text-accent-text shadow-card"
              aria-hidden="true"
            >
              <History size={17} strokeWidth={1.8} />
            </span>
          </CardHeader>
        </Card>
      </section>

      {summary.failedItemCount > 0 ? (
        <Alert variant="warning">
          <AlertIcon className="text-risk-review">
            <AlertTriangle size={16} strokeWidth={1.9} aria-hidden="true" />
          </AlertIcon>
          <span className="min-w-0 flex-1 text-subhead text-risk-review">
            累计有 {summary.failedItemCount.toLocaleString("zh-CN")}{" "}
            项移入失败，失败原因见对应批次明细。
          </span>
        </Alert>
      ) : null}

      {groups.map((group) => (
        <section
          key={group.key}
          aria-labelledby={`history-day-${group.key}`}
          className="flex flex-col gap-[10px]"
        >
          <div className={sectionHeading}>
            <h2 id={`history-day-${group.key}`} className={sectionTitle}>
              {group.label}
            </h2>
            <span className={sectionCount}>{group.entries.length} 次清理</span>
          </div>
          <div className="flex flex-col gap-3">
            {group.entries.map((entry) => (
              <HistoryBatchCard
                key={entry.id}
                entry={entry}
                expanded={expandedIds.has(entry.id)}
                onToggle={() => onToggle(entry.id)}
              />
            ))}
          </div>
        </section>
      ))}
    </>
  );
}

interface HistoryBatchCardProps {
  entry: CleanupHistoryEntry;
  expanded: boolean;
  onToggle: () => void;
}

function HistoryBatchCard({
  entry,
  expanded,
  onToggle,
}: HistoryBatchCardProps) {
  const clock = formatHistoryClock(entry.finishedAt);
  const allMoved = entry.failedCount === 0;
  const detailsId = `history-batch-${entry.id}`;

  return (
    <Card className="gap-0 overflow-hidden py-0">
      <div
        className={`flex flex-wrap items-center justify-between gap-3 ${listRowPadding}`}
      >
        <div className="flex min-w-0 flex-1 flex-col gap-[3px]">
          <div className="flex flex-wrap items-baseline gap-x-2 gap-y-1">
            <strong className="text-headline font-semibold tabular-nums">
              {clock || "时间未知"}
            </strong>
            <span className="text-subhead text-label-2 tabular-nums">
              已移入废纸篓 {entry.movedCount} 项 ·{" "}
              {formatBytes(entry.totalMovedBytes)}
            </span>
          </div>
          <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-subhead">
            {allMoved ? (
              <span className="inline-flex items-center gap-[5px] text-risk-safe">
                <CircleCheck size={13} strokeWidth={2} aria-hidden="true" />
                全部移入废纸篓
              </span>
            ) : (
              <span className="inline-flex items-center gap-[5px] text-risk-review">
                <AlertTriangle size={13} strokeWidth={2} aria-hidden="true" />
                移入失败 {entry.failedCount} 项
              </span>
            )}
            <span className="text-label-2">共 {entry.items.length} 条结果</span>
          </span>
        </div>
        <Button
          variant="secondary"
          size="sm"
          className="flex-none"
          aria-expanded={expanded}
          aria-controls={expanded ? detailsId : undefined}
          onClick={onToggle}
        >
          {expanded ? (
            <ChevronDown size={14} strokeWidth={2} aria-hidden="true" />
          ) : (
            <ChevronRight size={14} strokeWidth={2} aria-hidden="true" />
          )}
          {expanded ? "收起明细" : "查看明细"}
        </Button>
      </div>

      {expanded ? (
        <ul
          id={detailsId}
          className="m-0 list-none divide-y divide-separator border-t border-separator p-0"
          aria-label="清理批次明细"
        >
          {entry.items.length === 0 ? (
            <li className={`${listRowPadding} text-subhead text-label-2`}>
              这个批次没有记录明细。
            </li>
          ) : (
            entry.items.map((item, index) => (
              <li
                key={`${item.name}-${index}`}
                className={`flex items-start gap-[10px] ${listRowPadding}`}
              >
                {item.status === "moved" ? (
                  <CircleCheck
                    className="mt-[2px] shrink-0 text-risk-safe"
                    size={15}
                    strokeWidth={1.9}
                    aria-hidden="true"
                  />
                ) : (
                  <AlertTriangle
                    className="mt-[2px] shrink-0 text-red"
                    size={15}
                    strokeWidth={1.9}
                    aria-hidden="true"
                  />
                )}
                <div className="flex min-w-0 flex-1 flex-col gap-[2px]">
                  <div className="flex items-center justify-between gap-3">
                    <span
                      className="truncate text-body font-medium"
                      title={item.name}
                    >
                      {item.name}
                    </span>
                    <span className="flex-none text-subhead text-label-2 tabular-nums">
                      {formatBytes(item.bytes)}
                    </span>
                  </div>
                  <span
                    className={`text-subhead [overflow-wrap:anywhere] ${
                      item.status === "failed"
                        ? "text-risk-review"
                        : "text-label-2"
                    }`}
                  >
                    {item.status === "moved"
                      ? "已移入废纸篓"
                      : item.message
                        ? `移入失败：${item.message}`
                        : "移入失败"}
                  </span>
                </div>
              </li>
            ))
          )}
        </ul>
      ) : null}
    </Card>
  );
}
