import { useMemo, type RefObject } from "react";
import { AlertTriangle, FolderSearch } from "lucide-react";
import { EmptyState } from "@/shared/ui/EmptyState";
import {
  Alert,
  AlertBody,
  AlertDescription,
  AlertIcon,
  AlertTitle,
} from "@/shared/ui/alert";
import { Card } from "@/shared/ui/card";
import { Progress } from "@/shared/ui/progress";
import { AppSelector } from "@/features/scan/AppSelector";
import { DetectingState } from "@/features/scan/DetectingState";
import { PreScanCard } from "@/features/scan/PreScanCard";
import { RetainedTree } from "@/features/scan/RetainedTree";
import { ScanDetails } from "@/features/scan/ScanDetails";
import { countRetainedLeaves } from "@/features/scan/retainedTreeIndex";
import { countLeafRows } from "@/features/scan/treeIndex";
import type { RetainedSelection } from "@/features/scan/useRetainedSelection";
import type { TargetSelection } from "@/features/scan/useTargetSelection";
import { SizeDonut } from "@/features/visualization/SizeDonut";
import {
  formatBytes,
  formatDuration,
  formatTimestamp,
} from "@/shared/lib/format";
import {
  listRowPadding,
  pageStack,
  sectionCount,
  sectionDescription,
  sectionHeading,
  sectionTitle,
} from "@/shared/lib/ui";
import type {
  AppError,
  AppOverview,
  OverviewFocus,
  ScanApp,
  ScanProgress,
  ScanReport,
} from "@/entities/types";

interface OverviewPageProps {
  overview: AppOverview | null;
  overviewLoading: boolean;
  report: ScanReport | null;
  progress: ScanProgress | null;
  scanning: boolean;
  apps: readonly ScanApp[];
  selectedAppIds: readonly string[];
  onToggleApp: (appId: string) => void;
  selection: TargetSelection;
  retainedSelection: RetainedSelection;
  cleanupError: AppError | null;
  focus?: OverviewFocus | null;
  scrollRootRef: RefObject<HTMLElement | null>;
}

function formatScanMeta(
  cancelled: boolean,
  durationMs: number,
  finishedAt: string,
): string {
  return cancelled
    ? "扫描已取消 · 部分结果"
    : `用时 ${formatDuration(durationMs)} · ${formatTimestamp(finishedAt)}`;
}

export function OverviewPage({
  overview,
  overviewLoading,
  report,
  progress,
  scanning,
  apps,
  selectedAppIds,
  onToggleApp,
  selection,
  retainedSelection,
  cleanupError,
  focus = null,
  scrollRootRef,
}: OverviewPageProps) {
  const missingTargets =
    report?.targets.filter((target) => target.status === "missing").length ?? 0;
  const scanDetailsCount = useMemo(
    () => countLeafRows(selection.index),
    [selection.index],
  );
  const retainedCount = useMemo(
    () => countRetainedLeaves(retainedSelection.roots),
    [retainedSelection.roots],
  );
  const scanIssueCount = overview?.scanIssueCount ?? 0;
  const progressPercent =
    progress && progress.totalRules > 0
      ? Math.min(100, (progress.completedRules / progress.totalRules) * 100)
      : 0;
  const progressText = progress
    ? `已完成 ${progress.completedRules} / ${progress.totalRules} 个扫描项`
    : "正在准备扫描";
  const scanMeta = report
    ? formatScanMeta(report.cancelled, report.durationMs, report.finishedAt)
    : "";
  const retainedMeta = report
    ? formatScanMeta(
        report.cancelled,
        report.retainedDurationMs,
        report.retainedFinishedAt,
      )
    : "";

  return (
    <div className={pageStack}>
      {!report && !scanning && overview ? (
        <PreScanCard apps={apps} selectedIds={selectedAppIds} />
      ) : null}

      {!report && !scanning && overviewLoading ? <DetectingState /> : null}

      {overview && scanIssueCount > 0 ? (
        <Alert variant="warning" aria-labelledby="scope-issue-title">
          <AlertIcon className="text-risk-review">
            <AlertTriangle size={17} strokeWidth={1.9} aria-hidden="true" />
          </AlertIcon>
          <AlertBody>
            <AlertTitle id="scope-issue-title">
              部分应用数据根未通过校验
            </AlertTitle>
            <AlertDescription>{scanIssueCount} 个数据根已跳过</AlertDescription>
          </AlertBody>
        </Alert>
      ) : null}

      {cleanupError ? (
        <Alert variant="destructive">
          <AlertIcon className="text-red">
            <AlertTriangle size={17} strokeWidth={1.9} aria-hidden="true" />
          </AlertIcon>
          <span className="min-w-0 flex-1 text-body text-red">
            {cleanupError.message}
          </span>
        </Alert>
      ) : null}

      {scanning ? (
        <div aria-label="扫描进度">
          <Card className="gap-0 bg-linear-to-br from-bg-cell to-surface-lilac p-5">
            <div className="flex items-start justify-between gap-4">
              <div className="flex min-w-0 flex-col gap-[2px]">
                <strong className="text-headline font-semibold">
                  {progress?.currentRuleName
                    ? `正在检查 ${progress.currentRuleName}`
                    : progress &&
                        progress.totalRules > 0 &&
                        progress.completedRules >= progress.totalRules
                      ? "正在整理扫描结果"
                      : "正在准备扫描"}
                </strong>
                <span className="text-subhead text-label-2">
                  已检查 {progress?.filesSeen ?? 0} 个文件 ·{" "}
                  {formatBytes(progress?.bytesSeen ?? 0)}
                </span>
              </div>
              <span className="flex-none text-subhead text-label-2 tabular-nums">
                {progress?.completedRules ?? 0} / {progress?.totalRules ?? 0}{" "}
                个扫描项
              </span>
            </div>
            <Progress
              className="mt-4"
              value={Math.round(progressPercent)}
              aria-label="扫描完成进度"
              aria-valuetext={progressText}
            />
          </Card>
        </div>
      ) : null}

      {overview && !report ? (
        <section
          className="flex flex-col gap-5"
          aria-labelledby="app-select-heading"
        >
          <div className={sectionHeading}>
            <div className="min-w-0">
              <h2 id="app-select-heading" className={sectionTitle}>
                选择扫描应用
              </h2>
            </div>
          </div>
          {apps.length > 0 ? (
            <AppSelector
              apps={apps}
              selectedIds={selectedAppIds}
              disabled={scanning}
              onToggle={onToggleApp}
            />
          ) : (
            <Card className="gap-0 p-5 text-body text-label-2">
              本机磁盘未识别到已支持的 Agent 应用。
            </Card>
          )}
        </section>
      ) : null}

      {report && report.groups.length > 0 ? (
        <section
          className="flex flex-col gap-3"
          aria-labelledby="distribution-heading"
        >
          <div className={sectionHeading}>
            <div className="min-w-0">
              <h2 id="distribution-heading" className={sectionTitle}>
                空间分布
              </h2>
              <p className={sectionDescription}>可清理项的占用与占比</p>
            </div>
          </div>
          <Card className="gap-0 p-5">
            <SizeDonut
              groups={report.groups}
              apps={apps}
              totalAllocatedBytes={report.totalAllocatedBytes}
            />
          </Card>
        </section>
      ) : null}

      {report && report.issues.length > 0 ? (
        <section
          className="flex flex-col gap-3"
          aria-labelledby="issues-heading"
        >
          <div className={sectionHeading}>
            <div className="min-w-0">
              <h2 id="issues-heading" className={sectionTitle}>
                扫描提示
              </h2>
              {report.issuesSuppressed > 0 ? (
                <p className={sectionDescription}>
                  另有 {report.issuesSuppressed} 条未列出
                </p>
              ) : null}
            </div>
            <span className={sectionCount}>{report.issues.length} 条</span>
          </div>
          <Card className="gap-0 overflow-hidden py-0">
            <div className="divide-y-[0.5px] divide-separator">
              {report.issues.map((issue, index) => (
                <div
                  className={`flex items-start gap-3 ${listRowPadding}`}
                  key={`${issue.message}-${index}`}
                >
                  <span
                    className="inline-flex size-7 shrink-0 items-center justify-center rounded-[9px] bg-macaron-butter text-risk-review"
                    aria-hidden="true"
                  >
                    <AlertTriangle size={15} strokeWidth={1.9} />
                  </span>
                  <div className="flex min-w-0 flex-col gap-[2px]">
                    <strong className="text-body font-semibold [overflow-wrap:anywhere]">
                      {issue.path ?? issue.ruleId ?? "扫描问题"}
                    </strong>
                    <span className="text-subhead text-label-2">
                      {issue.message}
                    </span>
                  </div>
                </div>
              ))}
            </div>
          </Card>
        </section>
      ) : null}

      {report ? (
        <section
          className="flex flex-col gap-3"
          aria-labelledby="details-heading"
        >
          <div className={sectionHeading}>
            <div className="min-w-0">
              <h2 id="details-heading" className={sectionTitle}>
                扫描明细
              </h2>
              <p className={sectionDescription}>
                {scanMeta}
                {missingTargets > 0 ? ` · ${missingTargets} 个位置不存在` : ""}
              </p>
            </div>
            <span className={sectionCount}>
              {scanDetailsCount.toLocaleString("zh-CN")} 项
            </span>
          </div>

          {report.groups.length > 0 ? (
            <ScanDetails
              scanId={report.scanId}
              selection={selection}
              scrollRootRef={scrollRootRef}
              focus={focus?.kind === "target" ? focus : null}
            />
          ) : (
            <EmptyState
              icon={FolderSearch}
              title={report.cancelled ? "扫描已取消" : "未发现匹配项目"}
              description={
                report.cancelled
                  ? "本次扫描已取消，可重新开始扫描。"
                  : "本次扫描范围内没有命中内置规则的项目，可调整所选应用后再扫描。"
              }
            />
          )}
        </section>
      ) : null}

      {report && report.retained.length > 0 ? (
        <section
          className="flex flex-col gap-3"
          aria-labelledby="retained-heading"
        >
          <div className={sectionHeading}>
            <div className="min-w-0">
              <h2 id="retained-heading" className={sectionTitle}>
                建议保留项
              </h2>
              <p className={sectionDescription}>{retainedMeta}</p>
            </div>
            <span className={sectionCount}>
              {retainedCount.toLocaleString("zh-CN")} 项
            </span>
          </div>
          <RetainedTree
            scanId={report.scanId}
            selection={retainedSelection}
            focus={focus?.kind === "retained" ? focus : null}
          />
        </section>
      ) : null}
    </div>
  );
}
