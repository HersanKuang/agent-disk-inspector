import { useCallback, useMemo, useState } from "react";
import type { RetainedItem } from "@/entities/types";
import { buildRetainedTree, type RetainedTreeNode } from "./retainedTreeIndex";
import {
  deriveRetainedSelection,
  toggleAllRetainedNodes,
  toggleRetainedNode,
} from "./retainedSelection";
import type { NodeSelectionState } from "./treeIndex";

const EMPTY_SELECTION: ReadonlySet<string> = new Set();

export interface RetainedSelection {
  roots: RetainedTreeNode[];
  states: Map<string, NodeSelectionState>;
  targetIds: string[];
  targetBytes: number;
  selectableIds: string[];
  selectedCount: number;
  allSelected: boolean;
  someSelected: boolean;
  toggle: (nodeId: string, checked: boolean) => void;
  toggleAll: (checked: boolean) => void;
}

export function useRetainedSelection(
  items: readonly RetainedItem[],
  scanId: string | null,
): RetainedSelection {
  const roots = useMemo(() => buildRetainedTree(items), [items]);
  const [selection, setSelection] = useState<{
    scanId: string | null;
    ids: ReadonlySet<string>;
  }>(() => ({ scanId, ids: new Set() }));

  const activeIds =
    selection.scanId === scanId ? selection.ids : EMPTY_SELECTION;
  const derived = useMemo(
    () => deriveRetainedSelection(roots, activeIds),
    [roots, activeIds],
  );

  const toggle = useCallback(
    (nodeId: string, checked: boolean) => {
      setSelection((previous) => {
        const baseIds =
          previous.scanId === scanId ? previous.ids : EMPTY_SELECTION;
        return {
          scanId,
          ids: toggleRetainedNode(roots, baseIds, nodeId, checked),
        };
      });
    },
    [roots, scanId],
  );

  const toggleAll = useCallback(
    (checked: boolean) => {
      setSelection((previous) => {
        const baseIds =
          previous.scanId === scanId ? previous.ids : EMPTY_SELECTION;
        return {
          scanId,
          ids: toggleAllRetainedNodes(roots, baseIds, checked),
        };
      });
    },
    [roots, scanId],
  );

  return {
    roots,
    states: derived.states,
    targetIds: derived.targetIds,
    targetBytes: derived.targetBytes,
    selectableIds: derived.selectableIds,
    selectedCount: derived.selectedCount,
    allSelected: derived.allSelected,
    someSelected: derived.someSelected,
    toggle,
    toggleAll,
  };
}
