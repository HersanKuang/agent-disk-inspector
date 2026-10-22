import { useCallback, useMemo, useState } from "react";
import type { ScanGroup } from "@/entities/types";
import {
  buildTreeIndex,
  deriveSelection,
  toggleAll as toggleAllSelection,
  toggleSubtree,
  type NodeSelectionState,
  type TreeIndex,
} from "./treeIndex";

const EMPTY_SELECTION: ReadonlySet<string> = new Set();

export interface TargetSelection {
  index: TreeIndex;
  states: Map<string, NodeSelectionState>;
  targetIds: string[];
  targetBytes: number;
  selectedCount: number;
  allSelected: boolean;
  someSelected: boolean;
  toggle: (nodeId: string, checked: boolean) => void;
  toggleAll: (checked: boolean) => void;
}

export function useTargetSelection(
  groups: ScanGroup[],
  scanId: string | null,
): TargetSelection {
  const index = useMemo(() => buildTreeIndex(groups), [groups]);
  const [selection, setSelection] = useState<{
    scanId: string | null;
    ids: ReadonlySet<string>;
  }>(() => ({ scanId, ids: new Set() }));

  const activeIds =
    selection.scanId === scanId ? selection.ids : EMPTY_SELECTION;
  const derived = useMemo(
    () => deriveSelection(index, activeIds),
    [index, activeIds],
  );

  const toggle = useCallback(
    (nodeId: string, checked: boolean) => {
      setSelection((previous) => {
        const baseIds =
          previous.scanId === scanId ? previous.ids : EMPTY_SELECTION;
        return {
          scanId,
          ids: toggleSubtree(index, baseIds, nodeId, checked),
        };
      });
    },
    [index, scanId],
  );

  const toggleAll = useCallback(
    (checked: boolean) => {
      setSelection((previous) => {
        const baseIds =
          previous.scanId === scanId ? previous.ids : EMPTY_SELECTION;
        return {
          scanId,
          ids: toggleAllSelection(index, baseIds, checked),
        };
      });
    },
    [index, scanId],
  );

  return {
    index,
    states: derived.states,
    targetIds: derived.targetIds,
    targetBytes: derived.targetBytes,
    selectedCount: derived.selectedCount,
    allSelected: derived.allSelected,
    someSelected: derived.someSelected,
    toggle,
    toggleAll,
  };
}
