import { useCallback, useReducer } from "react";
import { executeCleanup, planCleanup } from "@/shared/api/client";
import { toAppError } from "@/shared/lib/errors";
import { cleanupReducer, initialCleanupState } from "./cleanupMachine";

export function useCleanup(scanId: string | null) {
  const [state, dispatch] = useReducer(cleanupReducer, initialCleanupState);

  const requestPlan = useCallback(
    async (targetIds: string[]) => {
      if (!scanId || targetIds.length === 0) return;
      dispatch({ type: "plan_requested" });
      try {
        const plan = await planCleanup(scanId, targetIds);
        dispatch({ type: "plan_ready", plan });
      } catch (cause) {
        dispatch({ type: "plan_failed", error: toAppError(cause) });
      }
    },
    [scanId],
  );

  const confirm = useCallback(async () => {
    if (!state.plan || state.phase !== "confirming") return;
    dispatch({ type: "execute_requested" });
    try {
      const result = await executeCleanup(state.plan.planId);
      dispatch({ type: "executed", result });
    } catch (cause) {
      dispatch({ type: "execute_failed", error: toAppError(cause) });
    }
  }, [state.plan, state.phase]);

  const dismissError = useCallback(
    () => dispatch({ type: "dismiss_error" }),
    [],
  );
  const reset = useCallback(() => dispatch({ type: "reset" }), []);

  return { state, requestPlan, confirm, dismissError, reset };
}
