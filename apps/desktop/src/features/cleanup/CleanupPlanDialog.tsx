import { AlertTriangle, CircleCheck, LoaderCircle, X } from "lucide-react";
import { RiskBadge } from "@/shared/ui/RiskBadge";
import { Alert, AlertIcon } from "@/shared/ui/alert";
import { Button } from "@/shared/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/shared/ui/dialog";
import { formatBytes } from "@/shared/lib/format";
import type { AppError, CleanupPlan, CleanupResult } from "@/entities/types";
import type { CleanupPhase } from "./cleanupMachine";

interface CleanupPlanDialogProps {
  plan: CleanupPlan;
  phase: CleanupPhase;
  result: CleanupResult | null;
  error: AppError | null;
  onConfirm: () => void;
  onClose: () => void;
}

export function CleanupPlanDialog({
  plan,
  phase,
  result,
  error,
  onConfirm,
  onClose,
}: CleanupPlanDialogProps) {
  const executing = phase === "executing";

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open && !executing) onClose();
      }}
    >
      <DialogContent
        showCloseButton={false}
        aria-describedby={undefined}
        onEscapeKeyDown={(event) => {
          if (executing) event.preventDefault();
        }}
        onInteractOutside={(event) => {
          if (executing) event.preventDefault();
        }}
      >
        <DialogHeader className="flex-row items-start justify-between gap-3 border-b border-separator bg-surface-lilac px-5 py-4">
          <div className="min-w-0">
            <DialogTitle>清理计划</DialogTitle>
          </div>
          <Button
            variant="ghost"
            size="icon-sm"
            className="-mt-0.5 -mr-1"
            aria-label="关闭清理计划"
            disabled={executing}
            onClick={onClose}
          >
            <X size={15} strokeWidth={2} aria-hidden="true" />
          </Button>
        </DialogHeader>

        <div className="scrollbar-subtle min-h-0 flex-1 overflow-auto px-5 py-4">
          {result ? (
            <div className="flex flex-col gap-4">
              <div className="flex items-start gap-3">
                <span
                  className="inline-flex size-9 shrink-0 items-center justify-center rounded-[11px] bg-macaron-mint text-risk-safe"
                  aria-hidden="true"
                >
                  <CircleCheck size={18} strokeWidth={1.9} />
                </span>
                <div className="flex min-w-0 flex-1 flex-col gap-[2px]">
                  <strong className="text-body font-semibold">
                    已移入废纸篓 {result.moved.length} 项
                  </strong>
                  <span className="text-subhead text-label-2 tabular-nums">
                    共 {formatBytes(result.totalMovedBytes)}
                  </span>
                </div>
              </div>
              {result.failed.length > 0 ? (
                <div className="flex flex-col gap-2 rounded-md bg-surface-pink p-4">
                  {result.failed.map((failure) => (
                    <div
                      key={`${failure.ruleId}-${failure.path}`}
                      className="flex items-start gap-2 text-subhead"
                    >
                      <AlertTriangle
                        className="mt-0.5 shrink-0 text-red"
                        size={14}
                        strokeWidth={2}
                        aria-hidden="true"
                      />
                      <div className="min-w-0 flex-1">
                        <strong className="block text-body font-semibold">
                          {failure.name}
                        </strong>
                        <span className="block text-label-2">
                          {failure.message}
                        </span>
                      </div>
                    </div>
                  ))}
                </div>
              ) : null}
            </div>
          ) : phase === "error" && error ? (
            <Alert variant="destructive">
              <AlertIcon className="text-red">
                <AlertTriangle size={16} strokeWidth={2} aria-hidden="true" />
              </AlertIcon>
              <span className="min-w-0 flex-1">{error.message}</span>
            </Alert>
          ) : (
            <ul className="divide-y divide-separator">
              {plan.items.map((item) => (
                <li
                  key={item.targetId}
                  className="flex items-start justify-between gap-3 py-3 first:pt-0 last:pb-0"
                >
                  <div className="min-w-0 flex-1">
                    <strong
                      className="block truncate text-body font-semibold"
                      title={item.path}
                    >
                      {item.name}
                    </strong>
                    <code
                      className="block truncate font-mono text-footnote text-label-2"
                      title={item.path}
                    >
                      {item.path}
                    </code>
                  </div>
                  <div className="flex flex-none flex-col items-end gap-1">
                    <span className="text-subhead text-label-2 tabular-nums">
                      {formatBytes(item.expectedAllocatedBytes)}
                    </span>
                    <RiskBadge risk={item.risk} />
                  </div>
                </li>
              ))}
            </ul>
          )}
        </div>

        <DialogFooter className="border-t border-separator px-5 py-4">
          {result ? (
            <>
              <span />
              <Button onClick={onClose}>完成</Button>
            </>
          ) : phase === "error" ? (
            <>
              <span />
              <Button onClick={onClose}>关闭</Button>
            </>
          ) : (
            <>
              <span className="text-subhead text-label-2 tabular-nums">
                共 {plan.items.length} 项 ·{" "}
                {formatBytes(plan.totalAllocatedBytes)}
              </span>
              <div className="flex items-center gap-2">
                <Button
                  variant="secondary"
                  disabled={executing}
                  onClick={onClose}
                >
                  取消
                </Button>
                <Button disabled={executing} onClick={onConfirm}>
                  {executing ? (
                    <LoaderCircle
                      className="animate-spin"
                      size={15}
                      strokeWidth={2}
                      aria-hidden="true"
                    />
                  ) : null}
                  {executing ? "正在移入" : "移入废纸篓"}
                </Button>
              </div>
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
