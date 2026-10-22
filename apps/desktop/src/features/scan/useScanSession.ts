import { useCallback, useEffect, useReducer, useRef } from "react";
import {
  cancelScan,
  getScanReport,
  getScanStatus,
  listenForScanFailed,
  listenForScanFinished,
  listenForScanProgress,
  startScan,
} from "@/shared/api/client";
import { toAppError } from "@/shared/lib/errors";
import {
  decideScanReconcile,
  initialScanState,
  scanReducer,
  type ScanAction,
} from "./scanMachine";

const MAX_EARLY_EVENTS = 128;
const RECONCILE_INTERVAL_MS = 1000;

export function useScanSession() {
  const [state, dispatch] = useReducer(scanReducer, initialScanState);
  const activeScanIdRef = useRef<string | null>(null);
  const earlyEventsRef = useRef<ScanAction[]>([]);

  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];

    const route = (action: ScanAction) => {
      if (disposed) return;
      if (activeScanIdRef.current === null) {
        if (earlyEventsRef.current.length < MAX_EARLY_EVENTS) {
          earlyEventsRef.current.push(action);
        }
        return;
      }
      dispatch(action);
    };

    const register = (promise: Promise<() => void>) => {
      promise
        .then((unlisten) => {
          if (disposed) unlisten();
          else unlisteners.push(unlisten);
        })
        .catch(() => undefined);
    };

    register(
      listenForScanProgress((progress) =>
        route({ type: "progress", progress }),
      ),
    );
    register(
      listenForScanFinished((report) => route({ type: "finished", report })),
    );
    register(
      listenForScanFailed((failure) =>
        route({ type: "failed", scanId: failure.scanId, error: failure.error }),
      ),
    );

    return () => {
      disposed = true;
      for (const unlisten of unlisteners) unlisten();
    };
  }, []);

  const phase = state.phase;
  const scanId = state.scanId;

  useEffect(() => {
    if (phase !== "scanning" || scanId === null) return;
    let disposed = false;
    let timer: number | null = null;

    const schedule = () => {
      if (disposed) return;
      timer = window.setTimeout(() => void reconcile(), RECONCILE_INTERVAL_MS);
    };

    const reconcile = async () => {
      if (disposed || activeScanIdRef.current !== scanId) return;
      let snapshot: Awaited<ReturnType<typeof getScanStatus>>;
      try {
        snapshot = await getScanStatus(scanId);
      } catch (cause) {
        if (disposed || activeScanIdRef.current !== scanId) return;
        const error = toAppError(cause);
        if (error.code === "scan_not_found") {
          dispatch({ type: "failed", scanId, error });
          return;
        }
        schedule();
        return;
      }
      if (disposed || activeScanIdRef.current !== scanId) return;
      const decision = decideScanReconcile(snapshot);
      if (decision.type === "fail") {
        dispatch({ type: "failed", scanId, error: decision.error });
        return;
      }
      if (decision.type === "fetch_report") {
        try {
          const report = await getScanReport(scanId);
          if (disposed || activeScanIdRef.current !== scanId) return;
          dispatch({ type: "finished", report });
          return;
        } catch {
          // 报告可能尚未写入或 IPC 短暂失败，下一轮对账继续补取。
          if (disposed || activeScanIdRef.current !== scanId) return;
        }
      }
      schedule();
    };

    schedule();
    return () => {
      disposed = true;
      if (timer !== null) window.clearTimeout(timer);
    };
  }, [phase, scanId]);

  const scan = useCallback(async (appIds: string[]) => {
    activeScanIdRef.current = null;
    earlyEventsRef.current = [];
    dispatch({ type: "scan_requested" });

    try {
      const { scanId } = await startScan(appIds);
      activeScanIdRef.current = scanId;
      dispatch({ type: "scan_started", scanId });

      const pending = earlyEventsRef.current;
      earlyEventsRef.current = [];
      for (const action of pending) dispatch(action);
    } catch (cause) {
      dispatch({ type: "start_failed", error: toAppError(cause) });
    }
  }, []);

  const cancel = useCallback(async () => {
    const scanId = activeScanIdRef.current;
    if (!scanId) return;
    try {
      await cancelScan(scanId);
    } catch (cause) {
      const error = toAppError(cause);
      if (error.code !== "scan_not_found") {
        dispatch({ type: "cancel_failed", error });
      }
    }
  }, []);

  const dismissError = useCallback(
    () => dispatch({ type: "dismiss_error" }),
    [],
  );

  const reset = useCallback(() => {
    activeScanIdRef.current = null;
    earlyEventsRef.current = [];
    dispatch({ type: "scan_reset" });
  }, []);

  const scanning = state.phase === "starting" || state.phase === "scanning";

  return { state, scanning, scan, cancel, dismissError, reset };
}
