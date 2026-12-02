import {
  Fragment,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from "react";
import { ChevronRight, List, Map as MapIcon } from "lucide-react";
import { revealRetainedNode, revealScanNode } from "@/shared/api/client";
import { EmptyState } from "@/shared/ui/EmptyState";
import { RiskBadge } from "@/shared/ui/RiskBadge";
import { Badge } from "@/shared/ui/badge";
import { Button } from "@/shared/ui/button";
import { Card } from "@/shared/ui/card";
import { ToggleGroup, ToggleGroupItem } from "@/shared/ui/toggle-group";
import {
  RowContextMenu,
  type RowContextMenuState,
} from "@/features/scan/RowContextMenu";
import { formatShare } from "@/features/scan/ranking";
import {
  OTHER_SLACK_NAME,
  buildSpaceMap,
  getSpaceMapChildren,
  getSpaceMapRevealTarget,
  getSpaceMapTrail,
  isSpaceMapDrillable,
  type SpaceMapFocus,
  type SpaceMapNode,
} from "@/features/visualization/spaceMap";
import {
  getTileLabelVisibility,
  resolveMapViewport,
} from "@/features/visualization/mapViewport";
import { layoutTreemap } from "@/features/visualization/treemap";
import { copyText } from "@/shared/lib/clipboard";
import { toAppError } from "@/shared/lib/errors";
import { formatBytes, formatTimestamp, riskLabels } from "@/shared/lib/format";
import {
  pageStack,
  sectionDescription,
  sectionHeading,
  sectionTitle,
} from "@/shared/lib/ui";
import { useElementSize } from "@/shared/lib/useElementSize";
import { cn } from "@/shared/lib/utils";
import { RankingPage } from "./RankingPage";
import type {
  AppError,
  OverviewFocus,
  RiskLevel,
  ScanApp,
  ScanReport,
} from "@/entities/types";

interface MapPageProps {
  report: ScanReport | null;
  apps: readonly ScanApp[];
  onOpenItem: (kind: OverviewFocus["kind"], id: string) => void;
  onGoOverview: () => void;
}

type MapView = "map" | "list";

interface SpaceMapMenuState extends RowContextMenuState {
  focus: SpaceMapFocus;
}

const tileTint: Record<RiskLevel | "retained" | "other", string> = {
  safe: "bg-risk-safe/15",
  regenerable: "bg-risk-regenerable/15",
  review: "bg-risk-review/20",
  protected: "bg-risk-protected/20",
  retained: "bg-fill-2",
  other: "bg-fill-2",
};
const riskOrder: RiskLevel[] = ["safe", "regenerable", "review", "protected"];
const riskSwatch: Record<RiskLevel, string> = {
  safe: "bg-risk-safe",
  regenerable: "bg-risk-regenerable",
  review: "bg-risk-review",
  protected: "bg-risk-protected",
};

export function MapPage({
  report,
  apps,
  onOpenItem,
  onGoOverview,
}: MapPageProps) {
  const [view, setView] = useState<MapView>("map");

  if (!report) {
    return (
      <div className={pageStack}>
        <EmptyState
          icon={MapIcon}
          title="还没有可绘制的空间地图"
          description="先在「空间检查」完成一次只读扫描，这里会用矩形面积展示各项占用，并提供等价的列表视图。"
          actionLabel="去空间检查"
          onAction={onGoOverview}
        />
      </div>
    );
  }

  const viewSwitch = (
    <ToggleGroup
      type="single"
      value={view}
      onValueChange={(value) => {
        if (value === "map" || value === "list") setView(value);
      }}
      aria-label="切换空间地图视图"
    >
      <ToggleGroupItem value="map">
        <MapIcon size={13} strokeWidth={2} aria-hidden="true" />
        地图
      </ToggleGroupItem>
      <ToggleGroupItem value="list">
        <List size={13} strokeWidth={2} aria-hidden="true" />
        列表
      </ToggleGroupItem>
    </ToggleGroup>
  );

  if (view === "list") {
    return (
      <RankingPage
        report={report}
        apps={apps}
        onOpenItem={onOpenItem}
        onGoOverview={onGoOverview}
        headerAction={viewSwitch}
      />
    );
  }

  return (
    <div className={pageStack}>
      <SpaceMapContent
        report={report}
        onOpenItem={onOpenItem}
        onGoOverview={onGoOverview}
        viewSwitch={viewSwitch}
      />
    </div>
  );
}

interface SpaceMapContentProps {
  report: ScanReport;
  onOpenItem: (kind: OverviewFocus["kind"], id: string) => void;
  onGoOverview: () => void;
  viewSwitch: ReactNode;
}

function SpaceMapContent({
  report,
  onOpenItem,
  onGoOverview,
  viewSwitch,
}: SpaceMapContentProps) {
  const data = useMemo(() => buildSpaceMap(report), [report]);
  const [zoomPath, setZoomPath] = useState<string[]>([]);
  const [activeKey, setActiveKey] = useState<string | null>(null);
  const [menu, setMenu] = useState<SpaceMapMenuState | null>(null);
  const [actionError, setActionError] = useState<AppError | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const noticeTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (noticeTimerRef.current !== null) {
        window.clearTimeout(noticeTimerRef.current);
      }
    };
  }, []);

  const children = useMemo(
    () => getSpaceMapChildren(data, zoomPath),
    [data, zoomPath],
  );
  const trail = useMemo(
    () => getSpaceMapTrail(data, zoomPath),
    [data, zoomPath],
  );
  const [mapElement, setMapElement] = useState<HTMLDivElement | null>(null);
  const measured = useElementSize(mapElement);
  const viewport = useMemo(
    () => resolveMapViewport(measured.width, measured.height),
    [measured.width, measured.height],
  );
  const layout = useMemo(
    () =>
      layoutTreemap(
        children.map((node) => ({ id: node.key, value: node.bytes })),
        viewport.width,
        viewport.height,
      ),
    [children, viewport.width, viewport.height],
  );
  const nodeByKey = useMemo(
    () => new Map(children.map((node) => [node.key, node])),
    [children],
  );
  const activeNode = activeKey ? (data.byKey.get(activeKey) ?? null) : null;
  const activeFocus = activeNode?.focus ?? null;

  const showNotice = useCallback((message: string) => {
    setNotice(message);
    if (noticeTimerRef.current !== null) {
      window.clearTimeout(noticeTimerRef.current);
    }
    noticeTimerRef.current = window.setTimeout(() => {
      setNotice(null);
      noticeTimerRef.current = null;
    }, 2000);
  }, []);

  const handleReveal = useCallback(
    async (focus: SpaceMapFocus) => {
      setActionError(null);
      setNotice(null);
      try {
        if (focus.kind === "target") {
          await revealScanNode(report.scanId, focus.id);
        } else {
          await revealRetainedNode(report.scanId, focus.id);
        }
      } catch (cause) {
        setActionError(toAppError(cause));
      }
    },
    [report.scanId],
  );

  const handleCopyPath = useCallback(
    async (path: string) => {
      setActionError(null);
      try {
        await copyText(path);
        showNotice("已复制路径");
      } catch {
        setActionError({
          code: "internal",
          message: "复制路径失败，请重试。",
          detail: null,
        });
      }
    },
    [showNotice],
  );

  const closeMenu = useCallback(() => setMenu(null), []);

  const handleTileContextMenu = (
    event: ReactMouseEvent<HTMLButtonElement>,
    node: SpaceMapNode,
  ) => {
    const focus = getSpaceMapRevealTarget(node);
    if (!focus) return;
    event.preventDefault();
    setActiveKey(node.key);
    const keyboardTriggered = event.clientX === 0 && event.clientY === 0;
    const rect = event.currentTarget.getBoundingClientRect();
    setMenu({
      nodeId: focus.id,
      path: node.path,
      focus,
      x: keyboardTriggered ? rect.left + 12 : event.clientX,
      y: keyboardTriggered ? rect.bottom - 6 : event.clientY,
    });
  };

  const header = (
    <div className={sectionHeading}>
      <div className="min-w-0">
        <h2 className={sectionTitle}>按占用面积展开当前报告</h2>
        <p className={`${sectionDescription} tabular-nums`}>
          {formatTimestamp(report.finishedAt)} · 顶层{" "}
          {data.roots.length.toLocaleString("zh-CN")} 项 · 合计{" "}
          {formatBytes(data.totalBytes)}
        </p>
      </div>
      {viewSwitch}
    </div>
  );

  if (data.roots.length === 0 || data.totalBytes === 0) {
    return (
      <section
        className="flex min-w-0 flex-1 flex-col gap-[10px]"
        aria-label="空间地图"
      >
        {header}
        <EmptyState
          icon={MapIcon}
          title="本次扫描没有可绘制的空间占用"
          description="这次扫描没有发现可清理项目或建议保留项，可以回到「空间检查」重新选择应用后再扫描。"
          actionLabel="去空间检查"
          onAction={onGoOverview}
        />
      </section>
    );
  }

  const crumbs = trail;
  const currentName = trail.length > 0 ? trail[trail.length - 1].name : "全部";
  const presentRisks = riskOrder.filter((risk) =>
    data.roots.some((root) => root.risk === risk),
  );
  const hasRetained = data.roots.some((root) => root.kind === "retained");
  const levelBytes = children.reduce(
    (total, node) => total + Math.max(0, node.bytes),
    0,
  );
  const hasStatus = actionError != null || notice != null;

  const drillInto = (node: SpaceMapNode) => {
    if (isSpaceMapDrillable(node)) {
      setZoomPath((previous) => [...previous, node.key]);
      setActiveKey(null);
    } else {
      setActiveKey(node.key);
    }
  };

  return (
    <section
      className="flex min-w-0 flex-1 flex-col gap-[10px]"
      aria-label="空间地图"
    >
      {header}

      <Card className="flex flex-1 flex-col gap-0 overflow-clip py-0">
        <div className="flex shrink-0 flex-wrap items-center gap-1 border-b border-separator bg-surface-lilac px-5 py-2">
          <nav
            className="flex min-w-0 flex-wrap items-center gap-1"
            aria-label="空间地图路径"
          >
            <BreadcrumbButton
              label="全部"
              current={crumbs.length === 0}
              onClick={() => {
                setZoomPath([]);
                setActiveKey(null);
              }}
            />
            {crumbs.map((node, index) => {
              const isLast = index === crumbs.length - 1;
              return (
                <Fragment key={node.key}>
                  <ChevronRight
                    className="shrink-0 text-label-2"
                    size={13}
                    strokeWidth={1.9}
                    aria-hidden="true"
                  />
                  <BreadcrumbButton
                    label={node.name}
                    current={isLast}
                    onClick={() => {
                      setZoomPath(zoomPath.slice(0, index + 1));
                      setActiveKey(null);
                    }}
                  />
                </Fragment>
              );
            })}
          </nav>
        </div>

        {hasStatus ? (
          <div className="flex min-h-10 shrink-0 flex-wrap items-center justify-between gap-x-3 gap-y-1 border-b border-separator px-5 text-subhead text-label-2">
            {actionError ? (
              <span role="alert" className="text-subhead text-red">
                {actionError.message}
              </span>
            ) : notice ? (
              <span role="status" className="text-subhead text-label-2">
                {notice}
              </span>
            ) : null}
          </div>
        ) : null}

        <div className="flex flex-1 flex-col px-5 py-4">
          {layout.length === 0 ? (
            <div className="flex min-h-[240px] flex-1 flex-col items-center justify-center gap-3 py-12 text-center">
              <p className="text-body text-label-2">
                当前层级没有可绘制的占用色块。
              </p>
              {zoomPath.length > 0 ? (
                <Button
                  variant="secondary"
                  onClick={() => {
                    setZoomPath(zoomPath.slice(0, -1));
                    setActiveKey(null);
                  }}
                >
                  返回上一级
                </Button>
              ) : null}
            </div>
          ) : (
            <div
              ref={setMapElement}
              className="relative min-h-[240px] w-full flex-1 overflow-hidden rounded-[12px] bg-surface-lilac ring-1 ring-separator ring-inset"
              role="group"
              aria-label={`空间地图：${currentName}，共 ${layout.length} 个色块`}
            >
              {layout.map((rect) => {
                const node = nodeByKey.get(rect.id);
                if (!node) return null;
                const riskLabel =
                  node.kind === "retained"
                    ? "建议保留"
                    : node.kind === "other"
                      ? OTHER_SLACK_NAME
                      : node.risk
                        ? riskLabels[node.risk]
                        : "可清理";
                const tintKey =
                  node.kind === "retained" || node.kind === "other"
                    ? node.kind
                    : (node.risk ?? "safe");
                const active = activeKey === node.key;
                const { showName, showBytes } = getTileLabelVisibility(
                  rect.width,
                  rect.height,
                );
                return (
                  <div
                    key={node.key}
                    className="absolute p-[1.5px]"
                    style={{
                      left: `${(rect.x / viewport.width) * 100}%`,
                      top: `${(rect.y / viewport.height) * 100}%`,
                      width: `${(rect.width / viewport.width) * 100}%`,
                      height: `${(rect.height / viewport.height) * 100}%`,
                    }}
                  >
                    <Button
                      variant="unstyled"
                      className={cn(
                        "flex h-full w-full flex-col items-start justify-start gap-0 overflow-hidden rounded-[8px] px-2 py-1.5 text-left font-normal transition-[box-shadow,filter] duration-[140ms] ease-out",
                        tileTint[tintKey],
                        active
                          ? "ring-2 ring-inset ring-accent"
                          : "hover:ring-1 hover:ring-inset hover:ring-accent/45 hover:brightness-[0.97]",
                      )}
                      aria-label={`${node.name}，${formatBytes(node.bytes)}，${riskLabel}`}
                      title={`${node.name}\n${formatBytes(node.bytes)} · ${riskLabel}\n${node.path}`}
                      onMouseEnter={() => setActiveKey(node.key)}
                      onFocus={() => setActiveKey(node.key)}
                      onContextMenu={(event) =>
                        handleTileContextMenu(event, node)
                      }
                      onClick={() => drillInto(node)}
                    >
                      {showName ? (
                        <span className="max-w-full truncate text-footnote leading-[1.3] font-semibold text-label">
                          {node.name}
                        </span>
                      ) : null}
                      {showBytes ? (
                        <span className="mt-[1px] text-footnote leading-[1.3] text-label-2 tabular-nums">
                          {formatBytes(node.bytes)}
                        </span>
                      ) : null}
                    </Button>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <div className="shrink-0 border-t border-separator bg-surface-lilac">
          <div className="flex min-h-[64px] items-center justify-between gap-3 px-5 py-3">
            {activeNode ? (
              <>
                <div className="flex min-w-0 flex-1 flex-col gap-[3px]">
                  <div className="flex min-h-6 flex-wrap items-center gap-2">
                    <strong
                      className="max-w-full truncate text-body font-semibold"
                      title={activeNode.path}
                    >
                      {activeNode.name}
                    </strong>
                    {activeNode.kind === "cleanable" && activeNode.risk ? (
                      <RiskBadge risk={activeNode.risk} />
                    ) : (
                      <Badge variant="muted">
                        {activeNode.kind === "other" ? "目录开销" : "建议保留"}
                      </Badge>
                    )}
                    <span className="text-subhead whitespace-nowrap text-label-2 tabular-nums">
                      {formatBytes(activeNode.bytes)}
                      {data.totalBytes > 0
                        ? ` · 占报告 ${formatShare(activeNode.bytes / data.totalBytes)}`
                        : ""}
                    </span>
                  </div>
                  <span
                    className="truncate font-mono text-footnote leading-[1.3] text-label-2"
                    title={activeNode.path}
                  >
                    {activeNode.path}
                  </span>
                </div>
                {activeFocus ? (
                  <Button
                    variant="secondary"
                    className="flex-none"
                    onClick={() => onOpenItem(activeFocus.kind, activeFocus.id)}
                  >
                    在空间检查中查看
                  </Button>
                ) : null}
              </>
            ) : (
              <div className="flex min-w-0 flex-1 flex-col gap-[3px]">
                <div className="flex min-h-6 flex-wrap items-center gap-2">
                  <strong className="max-w-full truncate text-body font-semibold">
                    {currentName}
                  </strong>
                  <Badge variant="muted">当前层级</Badge>
                  <span className="text-subhead whitespace-nowrap text-label-2 tabular-nums">
                    共 {children.length.toLocaleString("zh-CN")} 项 · 合计{" "}
                    {formatBytes(levelBytes)}
                  </span>
                </div>
                <p className="truncate text-footnote leading-[1.3] text-label-2">
                  悬停或聚焦色块查看名称、占用与风险；点击带子项的色块可继续下钻，右键可在访达中显示。
                </p>
              </div>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-x-4 gap-y-1 border-t border-separator px-5 py-2 text-footnote leading-[1.3] text-label-2">
            {presentRisks.map((risk) => (
              <span key={risk} className="inline-flex items-center gap-[5px]">
                <span
                  className={`size-[9px] shrink-0 rounded-[3px] ${riskSwatch[risk]}`}
                  aria-hidden="true"
                />
                {riskLabels[risk]}
              </span>
            ))}
            {hasRetained ? (
              <span className="inline-flex items-center gap-[5px]">
                <span
                  className="size-[9px] shrink-0 rounded-[3px] bg-fill"
                  aria-hidden="true"
                />
                建议保留
              </span>
            ) : null}
            <span className="ml-auto">
              色块面积为近似比例布局，具体数值以详情与列表视图为准
            </span>
          </div>
        </div>
      </Card>

      {menu ? (
        <RowContextMenu
          menu={menu}
          label="空间地图色块操作"
          onReveal={() => void handleReveal(menu.focus)}
          onCopyPath={handleCopyPath}
          onClose={closeMenu}
        />
      ) : null}
    </section>
  );
}

interface BreadcrumbButtonProps {
  label: string;
  current: boolean;
  onClick: () => void;
}

function BreadcrumbButton({ label, current, onClick }: BreadcrumbButtonProps) {
  return (
    <Button
      variant="ghost"
      size="sm"
      className={cn(
        "max-w-[220px] gap-0 px-2 text-body font-normal",
        current && "font-semibold text-label",
      )}
      aria-current={current ? "location" : undefined}
      onClick={onClick}
    >
      <span className="truncate">{label}</span>
    </Button>
  );
}
