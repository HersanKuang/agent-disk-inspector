import { useMemo, useState, type ReactNode } from "react";
import { ChartColumn, ChevronRight } from "lucide-react";
import { EmptyState } from "@/shared/ui/EmptyState";
import { RiskBadge } from "@/shared/ui/RiskBadge";
import { Badge } from "@/shared/ui/badge";
import { Button } from "@/shared/ui/button";
import { Card } from "@/shared/ui/card";
import { ToggleGroup, ToggleGroupItem } from "@/shared/ui/toggle-group";
import {
  buildRanking,
  filterRankingRows,
  formatShare,
  type RankingFilter,
  type RankingRow,
} from "@/features/scan/ranking";
import { formatBytes, formatTimestamp } from "@/shared/lib/format";
import {
  listRowPadding,
  pageStack,
  sectionDescription,
  sectionHeading,
  sectionTitle,
} from "@/shared/lib/ui";
import { cn } from "@/shared/lib/utils";
import type { OverviewFocus, ScanApp, ScanReport } from "@/entities/types";

interface RankingPageProps {
  report: ScanReport | null;
  apps: readonly ScanApp[];
  onOpenItem: (kind: OverviewFocus["kind"], id: string) => void;
  onGoOverview: () => void;
  headerAction?: ReactNode;
}

// 占用、比例列使用固定宽度，避免各行按自身文字宽度撑开列宽，导致占比进度条长度不一致。
const rankingColumns =
  "grid-cols-[32px_minmax(0,1fr)_96px_minmax(140px,220px)_76px_56px_16px] gap-x-3 max-[960px]:grid-cols-[32px_minmax(0,1fr)_96px_76px_56px_16px]";

export function RankingPage({
  report,
  apps,
  onOpenItem,
  onGoOverview,
  headerAction,
}: RankingPageProps) {
  const [filter, setFilter] = useState<RankingFilter>("all");
  const data = useMemo(
    () =>
      report
        ? buildRanking(report, apps)
        : { rows: [], totalBytes: 0, cleanableCount: 0, retainedCount: 0 },
    [report, apps],
  );
  const visibleRows = useMemo(
    () => filterRankingRows(data.rows, filter),
    [data.rows, filter],
  );

  if (!report) {
    return (
      <div className={pageStack}>
        <EmptyState
          icon={ChartColumn}
          title="还没有可排行的扫描结果"
          description="先在「空间检查」完成一次只读扫描，这里会按占用大小列出扫描项与建议保留项。"
          actionLabel="去空间检查"
          onAction={onGoOverview}
        />
      </div>
    );
  }

  if (data.rows.length === 0) {
    return (
      <div className={pageStack}>
        <EmptyState
          icon={ChartColumn}
          title="本次扫描没有可排行的项目"
          description="这次扫描没有发现可清理项目或建议保留项，可以回到「空间检查」重新选择应用后再扫描。"
          actionLabel="去空间检查"
          onAction={onGoOverview}
        />
      </div>
    );
  }

  const filters: Array<{
    id: RankingFilter;
    label: string;
    count: number;
  }> = [
    { id: "all", label: "全部", count: data.rows.length },
    { id: "cleanable", label: "可清理", count: data.cleanableCount },
    { id: "retained", label: "建议保留", count: data.retainedCount },
  ];

  return (
    <div className={pageStack}>
      <section className="flex flex-col gap-[10px]" aria-label="占用排行">
        <div className={sectionHeading}>
          <div className="min-w-0">
            <h2 className={sectionTitle}>按占用从大到小</h2>
            <p className={sectionDescription}>
              {formatTimestamp(report.finishedAt)} · 共{" "}
              {data.rows.length.toLocaleString("zh-CN")} 项 · 合计{" "}
              {formatBytes(data.totalBytes)}
            </p>
          </div>
          <div className="flex flex-wrap items-center justify-end gap-2">
            <ToggleGroup
              type="single"
              value={filter}
              onValueChange={(value) => {
                if (value) setFilter(value as RankingFilter);
              }}
              aria-label="筛选排行范围"
            >
              {filters.map((item) => (
                <ToggleGroupItem key={item.id} value={item.id}>
                  {item.label}
                  <span className="text-footnote tabular-nums opacity-70">
                    {item.count}
                  </span>
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
            {headerAction}
          </div>
        </div>

        <Card className="gap-0 overflow-hidden py-0">
          <div
            className={`grid ${rankingColumns} items-center border-b border-separator bg-surface-lilac ${listRowPadding} text-body font-semibold text-label-2`}
            aria-hidden="true"
          >
            <div className="text-center">排名</div>
            <div className="min-w-0 truncate">名称</div>
            <div>类型 / 风险</div>
            <div className="max-[960px]:hidden">占比</div>
            <div className="text-right">占用</div>
            <div className="text-right">比例</div>
            <div />
          </div>

          {visibleRows.length === 0 ? (
            <p className="px-5 py-6 text-body text-label-2">
              没有符合该筛选的项目。
            </p>
          ) : (
            <ol
              className="m-0 list-none divide-y divide-separator p-0"
              aria-label="占用排行列表"
            >
              {visibleRows.map((row, index) => (
                <li key={row.key} className="m-0 p-0">
                  <RankingItem
                    row={row}
                    rank={index + 1}
                    onOpen={() =>
                      onOpenItem(
                        row.kind === "cleanable" ? "target" : "retained",
                        row.focusId,
                      )
                    }
                  />
                </li>
              ))}
            </ol>
          )}
        </Card>
      </section>
    </div>
  );
}

interface RankingItemProps {
  row: RankingRow;
  rank: number;
  onOpen: () => void;
}

function RankingItem({ row, rank, onOpen }: RankingItemProps) {
  return (
    <Button
      variant="unstyled"
      className={`group grid w-full items-center justify-normal rounded-none text-left font-normal whitespace-normal transition-[background-color] duration-[140ms] ease-out hover:bg-surface-lilac ${listRowPadding} ${rankingColumns}`}
      title="在「空间检查」中查看"
      onClick={onOpen}
    >
      <span
        className={cn(
          "mx-auto inline-flex size-6 items-center justify-center rounded-full text-subhead font-semibold tabular-nums",
          rank === 1
            ? "bg-macaron-butter text-label"
            : rank === 2
              ? "bg-macaron-lilac text-label"
              : rank === 3
                ? "bg-macaron-mint text-label"
                : "bg-fill-2 text-label-2",
        )}
      >
        {rank}
      </span>
      <span className="flex min-w-0 flex-col gap-[3px] pr-2">
        <span className="truncate text-body font-semibold" title={row.path}>
          {row.name}
        </span>
        <span className="truncate text-subhead text-label-2">
          {row.subtitle}
        </span>
      </span>
      <span className="flex min-w-0 items-center justify-start">
        {row.kind === "cleanable" && row.risk ? (
          <RiskBadge risk={row.risk} />
        ) : (
          <Badge variant="muted">建议保留</Badge>
        )}
      </span>
      <span className="flex items-center max-[960px]:hidden" aria-hidden="true">
        <span className="block h-[7px] w-full overflow-hidden rounded-pill bg-fill-2">
          <span
            className={cn(
              "block h-full rounded-[inherit]",
              row.kind === "cleanable"
                ? "bg-linear-to-r from-accent to-chart-5"
                : "bg-label-2/55",
            )}
            style={{ width: `${Math.min(100, row.share * 100)}%` }}
          />
        </span>
      </span>
      <span className="text-right text-body whitespace-nowrap tabular-nums">
        {formatBytes(row.bytes)}
      </span>
      <span className="text-right text-subhead whitespace-nowrap text-label-2 tabular-nums">
        {formatShare(row.share)}
      </span>
      <ChevronRight
        className="shrink-0 text-label-2 transition-colors duration-[140ms] group-hover:text-label"
        size={15}
        strokeWidth={1.9}
        aria-hidden="true"
      />
      <span className="sr-only">在「空间检查」中查看 {row.name}</span>
    </Button>
  );
}
