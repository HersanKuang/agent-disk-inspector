import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";
import { ChevronDown, ChevronRight, File, Folder, Link2 } from "lucide-react";
import { revealScanNode } from "@/shared/api/client";
import { RiskBadge } from "@/shared/ui/RiskBadge";
import { Badge } from "@/shared/ui/badge";
import { Button } from "@/shared/ui/button";
import { Card } from "@/shared/ui/card";
import { copyText } from "@/shared/lib/clipboard";
import { toAppError } from "@/shared/lib/errors";
import { formatBytes } from "@/shared/lib/format";
import { listRowPadding } from "@/shared/lib/ui";
import { cn } from "@/shared/lib/utils";
import { RevealButton } from "./RevealButton";
import { RowContextMenu, type RowContextMenuState } from "./RowContextMenu";
import { SelectionCheckbox } from "./SelectionCheckbox";
import {
  OVERSCAN,
  buildRowOffsets,
  rowHeight,
  visibleRowRange,
} from "./rowLayout";
import {
  ancestorIds,
  defaultCollapsedIds,
  visibleRows,
  type TreeIndex,
} from "./treeIndex";
import type { TargetSelection } from "./useTargetSelection";
import type { AppError } from "@/entities/types";

interface ScanDetailsProps {
  scanId: string;
  selection: TargetSelection;
  scrollRootRef: RefObject<HTMLElement | null>;
  focus?: { id: string; seq: number } | null;
}

const GRID_COLUMNS = "grid-cols-[36px_minmax(0,1fr)_104px_80px_124px]";

interface ScrollMetrics {
  scrollTop: number;
  viewportHeight: number;
  listTop: number;
}

export function ScanDetails({
  scanId,
  selection,
  scrollRootRef,
  focus = null,
}: ScanDetailsProps) {
  const { index, states, allSelected, someSelected, toggle, toggleAll } =
    selection;
  const defaultCollapsed = useMemo(() => defaultCollapsedIds(index), [index]);
  const [collapseState, setCollapseState] = useState<{
    index: TreeIndex;
    ids: ReadonlySet<string>;
  }>(() => {
    const ids = new Set(defaultCollapsed);
    if (focus && index.byId.has(focus.id)) {
      for (const id of ancestorIds(index, focus.id)) ids.delete(id);
    }
    return { index, ids };
  });
  const collapsedIds =
    collapseState.index === index ? collapseState.ids : defaultCollapsed;
  const rows = useMemo(
    () => visibleRows(index, collapsedIds),
    [index, collapsedIds],
  );
  const offsets = useMemo(() => buildRowOffsets(rows), [rows]);
  const listRef = useRef<HTMLDivElement>(null);
  const noticeTimerRef = useRef<number | null>(null);
  const [metrics, setMetrics] = useState<ScrollMetrics>({
    scrollTop: 0,
    viewportHeight: 480,
    listTop: 0,
  });
  const [actionError, setActionError] = useState<AppError | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [menu, setMenu] = useState<RowContextMenuState | null>(null);
  const [highlightId, setHighlightId] = useState<string | null>(() =>
    focus && index.byId.has(focus.id) ? focus.id : null,
  );
  const focusScrolledRef = useRef(false);
  const highlightTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (noticeTimerRef.current !== null) {
        window.clearTimeout(noticeTimerRef.current);
      }
      if (highlightTimerRef.current !== null) {
        window.clearTimeout(highlightTimerRef.current);
      }
    };
  }, []);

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
    async (nodeId: string) => {
      setActionError(null);
      try {
        await revealScanNode(scanId, nodeId);
      } catch (cause) {
        setActionError(toAppError(cause));
      }
    },
    [scanId],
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

  useEffect(() => {
    const list = listRef.current;
    if (!list) return;
    const handleContextMenu = (event: MouseEvent) => {
      const rowElement =
        event.target instanceof Element
          ? event.target.closest<HTMLElement>("[data-node-id]")
          : null;
      const row = rowElement
        ? rows.find((item) => item.id === rowElement.dataset.nodeId)
        : undefined;
      if (!rowElement || !row) return;
      event.preventDefault();
      const keyboardTriggered = event.clientX === 0 && event.clientY === 0;
      const rect = rowElement.getBoundingClientRect();
      setMenu({
        nodeId: row.id,
        path: row.node.path,
        x: keyboardTriggered ? rect.left + 12 : event.clientX,
        y: keyboardTriggered ? rect.bottom - 6 : event.clientY,
      });
    };
    list.addEventListener("contextmenu", handleContextMenu);
    return () => list.removeEventListener("contextmenu", handleContextMenu);
  }, [rows]);

  const toggleCollapsed = useCallback(
    (nodeId: string) => {
      setCollapseState((previous) => {
        const base = previous.index === index ? previous.ids : defaultCollapsed;
        const ids = new Set(base);
        if (ids.has(nodeId)) ids.delete(nodeId);
        else ids.add(nodeId);
        return { index, ids };
      });
    },
    [defaultCollapsed, index],
  );

  useEffect(() => {
    if (focusScrolledRef.current || !focus) return;
    const position = rows.findIndex((row) => row.id === focus.id);
    if (position < 0) return;
    focusScrolledRef.current = true;
    const root = scrollRootRef.current;
    const list = listRef.current;
    if (root && list) {
      const rootRect = root.getBoundingClientRect();
      const listRect = list.getBoundingClientRect();
      const listTop = listRect.top - rootRect.top + root.scrollTop;
      const targetTop = Math.max(0, listTop + offsets[position] - 16);
      const reduceMotion =
        window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ??
        false;
      root.scrollTo({
        top: targetTop,
        behavior: reduceMotion ? "auto" : "smooth",
      });
    }
    highlightTimerRef.current = window.setTimeout(() => {
      setHighlightId(null);
      highlightTimerRef.current = null;
    }, 2600);
  }, [focus, rows, offsets, scrollRootRef]);

  const measure = useCallback(() => {
    const root = scrollRootRef.current;
    const list = listRef.current;
    if (!root || !list) return;
    const rootRect = root.getBoundingClientRect();
    const listRect = list.getBoundingClientRect();
    const next: ScrollMetrics = {
      scrollTop: root.scrollTop,
      viewportHeight: root.clientHeight,
      listTop: listRect.top - rootRect.top + root.scrollTop,
    };
    setMetrics((previous) =>
      previous.scrollTop === next.scrollTop &&
      previous.viewportHeight === next.viewportHeight &&
      previous.listTop === next.listTop
        ? previous
        : next,
    );
  }, [scrollRootRef]);

  useEffect(() => {
    const root = scrollRootRef.current;
    if (!root) return;
    measure();
    root.addEventListener("scroll", measure, { passive: true });
    const observer = new ResizeObserver(measure);
    observer.observe(root);
    window.addEventListener("resize", measure);
    return () => {
      root.removeEventListener("scroll", measure);
      observer.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [measure, scrollRootRef]);

  const mountedIndexRef = useRef(index);
  useEffect(() => {
    if (mountedIndexRef.current === index) return;
    mountedIndexRef.current = index;
    const root = scrollRootRef.current;
    if (!root) return;
    root.scrollTop = 0;
    measure();
  }, [index, measure, scrollRootRef]);

  const totalHeight = offsets[offsets.length - 1] ?? 0;
  const maxRelativeTop = Math.max(0, totalHeight - metrics.viewportHeight);
  const relativeTop = Math.min(
    Math.max(metrics.scrollTop - metrics.listTop, 0),
    maxRelativeTop,
  );
  const { start, end } = visibleRowRange(
    offsets,
    relativeTop,
    metrics.viewportHeight,
    OVERSCAN,
  );
  const visibleRowsSlice = rows.slice(start, end);
  const hasStatus = actionError != null || notice != null;

  return (
    <Card className="gap-0 overflow-clip py-0">
      <div className="sticky top-0 z-[1] bg-bg-cell">
        {hasStatus ? (
          <div
            className={`flex min-h-10 flex-wrap items-center justify-between gap-x-3 gap-y-1 ${listRowPadding} text-subhead text-label-2`}
          >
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
        <div
          className={`grid ${GRID_COLUMNS} items-center border-b border-separator bg-surface-lilac ${listRowPadding} text-body font-semibold text-label-2`}
        >
          <div className="flex items-center justify-center">
            <SelectionCheckbox
              checked={allSelected}
              indeterminate={someSelected && !allSelected}
              disabled={index.selectableRootIds.length === 0}
              label="全选当前扫描项"
              onChange={toggleAll}
            />
          </div>
          <div className="min-w-0 truncate pl-2 pr-3">名称</div>
          <div className="pl-2 text-right tabular-nums">占用</div>
          <div className="text-right tabular-nums">文件</div>
          <div className="pl-3">风险</div>
        </div>
      </div>

      <div
        ref={listRef}
        className="relative"
        role="list"
        aria-label="扫描明细"
        style={{ height: totalHeight }}
      >
        {visibleRowsSlice.map((row, offset) => {
          const position = start + offset;
          const state = states.get(row.id) ?? "none";
          const checked = state === "all";
          const indeterminate = state === "some";
          const Icon =
            row.node.kind === "directory"
              ? Folder
              : row.node.kind === "symlink"
                ? Link2
                : File;
          const hasChildren =
            row.node.kind === "directory" && row.childIds.length > 0;
          const isCollapsed = collapsedIds.has(row.id);
          const isRoot = row.depth === 0;
          const isLast = position === rows.length - 1;
          const highlighted = highlightId === row.id;

          return (
            <div
              key={row.id}
              role="listitem"
              data-node-id={row.id}
              className={cn(
                `absolute inset-x-0 grid ${GRID_COLUMNS} items-center border-separator px-5 transition-[background-color] duration-[140ms] ease-out`,
                isLast ? "border-b-0" : "border-b",
                highlighted
                  ? "bg-accent/10 hover:bg-accent/10"
                  : "hover:bg-surface-lilac",
              )}
              style={{ top: offsets[position], height: rowHeight(row) }}
            >
              <div className="flex items-center justify-center">
                <SelectionCheckbox
                  checked={checked}
                  indeterminate={indeterminate}
                  disabled={!row.selectable}
                  label={
                    row.selectable
                      ? `选择 ${row.node.path}`
                      : row.node.kind === "symlink"
                        ? `${row.node.path} 为符号链接，不可选择`
                        : `${row.node.path} 受保护，不可选择`
                  }
                  onChange={(nextChecked) => toggle(row.id, nextChecked)}
                />
              </div>

              <div
                className={`flex min-w-0 gap-2 ${
                  isRoot ? "items-start" : "items-center"
                }`}
                style={{ paddingLeft: `${8 + row.depth * 16}px` }}
              >
                {hasChildren ? (
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    className="shrink-0 self-center"
                    aria-expanded={!isCollapsed}
                    aria-label={`${isCollapsed ? "展开" : "折叠"} ${row.node.path}`}
                    onClick={() => toggleCollapsed(row.id)}
                  >
                    {isCollapsed ? (
                      <ChevronRight
                        size={15}
                        strokeWidth={1.9}
                        aria-hidden="true"
                      />
                    ) : (
                      <ChevronDown
                        size={15}
                        strokeWidth={1.9}
                        aria-hidden="true"
                      />
                    )}
                  </Button>
                ) : (
                  <span className="size-6 shrink-0" aria-hidden="true" />
                )}

                {isRoot ? (
                  <>
                    <span
                      className="flex h-6 shrink-0 items-center"
                      aria-hidden="true"
                    >
                      <Icon
                        className="shrink-0 text-accent"
                        size={15}
                        strokeWidth={1.8}
                      />
                    </span>
                    <div className="flex min-w-0 flex-1 items-center gap-2">
                      <div className="flex min-w-0 flex-1 flex-col">
                        <div className="flex min-h-6 min-w-0 items-center gap-2">
                          <span
                            className="min-w-0 truncate text-body font-semibold"
                            title={row.node.path}
                          >
                            {row.node.name}
                          </span>
                          {row.category ? (
                            <Badge
                              variant="muted"
                              className="shrink-0 max-lg:hidden"
                            >
                              {row.category}
                            </Badge>
                          ) : null}
                        </div>
                        <div className="flex h-5 min-w-0 items-center">
                          <span
                            className="min-w-0 flex-1 truncate font-mono text-footnote text-label-2"
                            title={row.node.path}
                          >
                            {row.node.path}
                          </span>
                        </div>
                      </div>
                      <span className="-mr-2.5 flex shrink-0">
                        <RevealButton
                          path={row.node.path}
                          onReveal={() => void handleReveal(row.id)}
                        />
                      </span>
                    </div>
                  </>
                ) : (
                  <>
                    <Icon
                      className="shrink-0 text-label-2"
                      size={15}
                      strokeWidth={1.8}
                      aria-hidden="true"
                    />
                    <span
                      className="min-w-0 flex-1 truncate text-body"
                      title={row.node.path}
                    >
                      {row.node.name}
                    </span>
                    <span className="-mr-2.5 flex shrink-0">
                      <RevealButton
                        path={row.node.path}
                        onReveal={() => void handleReveal(row.id)}
                      />
                    </span>
                  </>
                )}
              </div>

              <span
                className={`truncate pl-2 text-right text-body tabular-nums ${
                  isRoot ? "font-semibold" : ""
                }`}
              >
                {formatBytes(row.node.allocatedBytes)}
              </span>
              <span className="text-right text-subhead text-label-2 tabular-nums">
                {row.node.fileCount.toLocaleString("zh-CN")}
              </span>
              <div className="flex min-w-0 items-center pl-3">
                {isRoot ? <RiskBadge risk={row.risk} /> : null}
              </div>
            </div>
          );
        })}
      </div>

      {menu ? (
        <RowContextMenu
          menu={menu}
          onReveal={handleReveal}
          onCopyPath={handleCopyPath}
          onClose={closeMenu}
        />
      ) : null}
    </Card>
  );
}
