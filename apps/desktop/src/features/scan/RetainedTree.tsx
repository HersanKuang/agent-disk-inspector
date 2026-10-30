import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ChevronDown, ChevronRight, File, Folder, Link2 } from "lucide-react";
import { revealRetainedNode } from "@/shared/api/client";
import { Badge } from "@/shared/ui/badge";
import { Button } from "@/shared/ui/button";
import { Card } from "@/shared/ui/card";
import { copyText } from "@/shared/lib/clipboard";
import { toAppError } from "@/shared/lib/errors";
import { formatBytes } from "@/shared/lib/format";
import { listRowPadding, tagText } from "@/shared/lib/ui";
import { cn } from "@/shared/lib/utils";
import type { AppError } from "@/entities/types";
import { RevealButton } from "./RevealButton";
import { RowContextMenu, type RowContextMenuState } from "./RowContextMenu";
import { SelectionCheckbox } from "./SelectionCheckbox";
import {
  collectRetainedPurposes,
  collectRetainedUsage,
  retainedAncestorIds,
  visibleRetainedRows,
} from "./retainedTreeIndex";
import {
  canToggleRetainedNode,
  isRetainedSelectable,
} from "./retainedSelection";
import type { RetainedSelection } from "./useRetainedSelection";

interface RetainedTreeProps {
  scanId: string;
  selection: RetainedSelection;
  focus?: { id: string; seq: number } | null;
}

const GRID_COLUMNS = "grid-cols-[36px_minmax(0,1fr)_104px_80px_176px]";
const EMPTY_EXPANDED: ReadonlySet<string> = new Set();

export function RetainedTree({
  scanId,
  selection,
  focus = null,
}: RetainedTreeProps) {
  const {
    roots,
    states,
    selectableIds,
    allSelected,
    someSelected,
    toggle,
    toggleAll,
  } = selection;
  const [expandedState, setExpandedState] = useState<{
    roots: RetainedSelection["roots"];
    ids: ReadonlySet<string>;
  }>(() => {
    const focusAncestors = focus ? retainedAncestorIds(roots, focus.id) : null;
    return { roots, ids: new Set(focusAncestors ?? []) };
  });
  const expandedIds =
    expandedState.roots === roots ? expandedState.ids : EMPTY_EXPANDED;
  const rows = useMemo(
    () => visibleRetainedRows(roots, expandedIds),
    [roots, expandedIds],
  );
  const usages = useMemo(() => collectRetainedUsage(roots), [roots]);
  const purposes = useMemo(() => collectRetainedPurposes(roots), [roots]);

  const listRef = useRef<HTMLUListElement>(null);
  const noticeTimerRef = useRef<number | null>(null);
  const [actionError, setActionError] = useState<AppError | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [menu, setMenu] = useState<RowContextMenuState | null>(null);
  const [highlightPath, setHighlightPath] = useState<string | null>(() =>
    focus && retainedAncestorIds(roots, focus.id) !== null ? focus.id : null,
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

  useEffect(() => {
    if (focusScrolledRef.current || !focus) return;
    if (!rows.some(({ node }) => node.path === focus.id)) return;
    focusScrolledRef.current = true;
    const list = listRef.current;
    if (list) {
      let target: HTMLElement | null = null;
      for (const element of list.querySelectorAll<HTMLElement>(
        "[data-retained-path]",
      )) {
        if (element.dataset.retainedPath === focus.id) {
          target = element;
          break;
        }
      }
      if (target) {
        const reduceMotion =
          window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ??
          false;
        target.scrollIntoView({
          block: "center",
          behavior: reduceMotion ? "auto" : "smooth",
        });
      }
    }
    highlightTimerRef.current = window.setTimeout(() => {
      setHighlightPath(null);
      highlightTimerRef.current = null;
    }, 2600);
  }, [focus, rows]);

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
    async (path: string) => {
      setActionError(null);
      try {
        await revealRetainedNode(scanId, path);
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
          ? event.target.closest<HTMLElement>("[data-retained-path]")
          : null;
      const path = rowElement?.dataset.retainedPath;
      if (!rowElement || !path) return;
      const row = rows.find((item) => item.node.path === path);
      if (!row) return;
      event.preventDefault();
      const keyboardTriggered = event.clientX === 0 && event.clientY === 0;
      const rect = rowElement.getBoundingClientRect();
      setMenu({
        nodeId: path,
        path,
        x: keyboardTriggered ? rect.left + 12 : event.clientX,
        y: keyboardTriggered ? rect.bottom - 6 : event.clientY,
      });
    };
    list.addEventListener("contextmenu", handleContextMenu);
    return () => list.removeEventListener("contextmenu", handleContextMenu);
  }, [rows]);

  const toggleExpanded = (nodeId: string) => {
    setExpandedState((previous) => {
      const base = previous.roots === roots ? previous.ids : EMPTY_EXPANDED;
      const ids = new Set(base);
      if (ids.has(nodeId)) ids.delete(nodeId);
      else ids.add(nodeId);
      return { roots, ids };
    });
  };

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
              disabled={selectableIds.length === 0}
              label="全选建议保留项"
              onChange={toggleAll}
            />
          </div>
          <div className="min-w-0 truncate pl-2 pr-3">名称</div>
          <div className="pl-2 text-right tabular-nums">占用</div>
          <div className="text-right tabular-nums">文件</div>
          <div className="px-3">用途</div>
        </div>
      </div>

      <ul
        ref={listRef}
        className="divide-y divide-separator"
        aria-label="建议保留项列表"
      >
        {rows.map(({ node, depth }) => {
          const hasChildren = node.children.length > 0;
          const expanded = hasChildren && expandedIds.has(node.id);
          const isRoot = depth === 0;
          const selectable = isRetainedSelectable(node);
          const canToggle = canToggleRetainedNode(node, isRoot);
          const state = states.get(node.id) ?? "none";
          const usage = usages.get(node.id) ?? {
            allocatedBytes: 0,
            fileCount: 0,
            measured: false,
          };
          const purpose = purposes.get(node.id);
          const checkboxLabel = canToggle
            ? isRoot && !selectable
              ? `选择 ${node.path} 下的全部建议保留项`
              : `选择 ${node.path}`
            : node.item
              ? `${node.path} 为符号链接，不可选择`
              : isRoot
                ? `${node.path} 为应用数据根，请选择具体保留项`
                : `${node.path} 为分组目录，不可直接选择`;
          const Icon =
            node.kind === "symlink"
              ? Link2
              : node.kind === "directory"
                ? Folder
                : File;

          return (
            <li key={node.id}>
              <div
                data-retained-path={node.path}
                className={cn(
                  `grid ${GRID_COLUMNS} min-h-12 items-center transition-[background-color] duration-[140ms] ease-out ${listRowPadding}`,
                  highlightPath === node.path
                    ? "bg-accent/10 hover:bg-accent/10"
                    : "hover:bg-surface-lilac",
                )}
              >
                <div className="flex items-center justify-center">
                  <SelectionCheckbox
                    checked={state === "all"}
                    indeterminate={state === "some"}
                    disabled={!canToggle}
                    label={checkboxLabel}
                    onChange={(nextChecked) => toggle(node.id, nextChecked)}
                  />
                </div>

                <div
                  className="flex min-w-0 items-center gap-2"
                  style={{ paddingLeft: `${8 + depth * 16}px` }}
                >
                  {hasChildren ? (
                    <Button
                      variant="ghost"
                      size="icon-sm"
                      className="shrink-0"
                      aria-expanded={expanded}
                      aria-label={`${expanded ? "折叠" : "展开"} ${node.path}`}
                      onClick={() => toggleExpanded(node.id)}
                    >
                      {expanded ? (
                        <ChevronDown
                          size={15}
                          strokeWidth={1.9}
                          aria-hidden="true"
                        />
                      ) : (
                        <ChevronRight
                          size={15}
                          strokeWidth={1.9}
                          aria-hidden="true"
                        />
                      )}
                    </Button>
                  ) : (
                    <span className="size-6 shrink-0" aria-hidden="true" />
                  )}
                  <Icon
                    className={`shrink-0 ${isRoot ? "text-accent" : "text-label-2"}`}
                    size={15}
                    strokeWidth={1.8}
                    aria-hidden="true"
                  />
                  <div className="flex min-w-0 flex-1 items-center gap-2">
                    <span
                      className={`min-w-0 truncate text-body ${
                        isRoot ? "font-semibold" : ""
                      }`}
                      title={node.path}
                    >
                      {node.name}
                    </span>
                    {isRoot && node.category ? (
                      <Badge variant="muted" className="shrink-0 max-lg:hidden">
                        {node.category}
                      </Badge>
                    ) : null}
                  </div>
                  <span className="-mr-2.5 flex shrink-0">
                    <RevealButton
                      path={node.path}
                      onReveal={() => void handleReveal(node.path)}
                    />
                  </span>
                </div>

                <span className="truncate pl-2 text-right text-body tabular-nums">
                  {usage.measured ? formatBytes(usage.allocatedBytes) : "—"}
                </span>
                <span className="text-right text-subhead text-label-2 tabular-nums">
                  {usage.measured
                    ? usage.fileCount.toLocaleString("zh-CN")
                    : "—"}
                </span>
                <div className="flex min-w-0 items-center px-3">
                  {purpose ? (
                    <Badge
                      variant="secondary"
                      className="max-w-full min-w-0"
                      title={purpose.all.join("、")}
                    >
                      <span className={tagText}>
                        <span className="min-w-0 truncate">
                          {purpose.primary}
                        </span>
                      </span>
                      {purpose.all.length > 1 ? (
                        <span
                          className={`${tagText} shrink-0 font-semibold tabular-nums`}
                        >
                          +{purpose.all.length - 1}
                        </span>
                      ) : null}
                    </Badge>
                  ) : (
                    <span className="text-label-2">—</span>
                  )}
                </div>
              </div>
            </li>
          );
        })}
      </ul>

      {menu ? (
        <RowContextMenu
          menu={menu}
          label="建议保留项操作"
          onReveal={handleReveal}
          onCopyPath={handleCopyPath}
          onClose={closeMenu}
        />
      ) : null}
    </Card>
  );
}
