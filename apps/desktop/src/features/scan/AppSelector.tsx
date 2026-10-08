import { AlertTriangle, Check } from "lucide-react";
import { Button } from "@/shared/ui/button";
import { cn } from "@/shared/lib/utils";
import type { ScanApp } from "@/entities/types";

interface AppSelectorProps {
  apps: readonly ScanApp[];
  selectedIds: readonly string[];
  disabled: boolean;
  onToggle: (appId: string) => void;
}

const grid =
  "grid grid-cols-[repeat(auto-fill,minmax(148px,1fr))] gap-3 max-[960px]:grid-cols-[repeat(auto-fill,minmax(132px,1fr))]";

const candidateHint =
  "inline-flex items-center gap-1 text-footnote leading-[1.35] whitespace-nowrap text-risk-review";

export function monogram(name: string): string {
  const trimmed = name.trim();
  return trimmed.length > 0 ? trimmed.charAt(0).toUpperCase() : "?";
}

export function AppSelector({
  apps,
  selectedIds,
  disabled,
  onToggle,
}: AppSelectorProps) {
  return (
    <div className={grid} role="group" aria-label="选择要扫描的应用">
      {apps.map((app) => {
        const selected = selectedIds.includes(app.id);
        const tileState = selected
          ? "bg-linear-to-br from-accent-fill to-accent-fill-2 text-on-accent shadow-accent"
          : "bg-macaron-lilac text-accent-text";

        return (
          <Button
            key={app.id}
            type="button"
            variant="unstyled"
            role="checkbox"
            aria-checked={selected}
            aria-label={`选择扫描 ${app.name}`}
            className={cn(
              "group relative flex min-h-[138px] w-full min-w-0 flex-col items-center justify-center gap-2 rounded-lg border p-4 text-center whitespace-normal transition-[background-color,border-color,box-shadow,transform] duration-[140ms] ease-out",
              selected
                ? "border-accent/60 bg-linear-to-b from-surface-lilac to-bg-cell shadow-card ring-1 ring-accent/15"
                : "border-separator bg-bg-cell hover:-translate-y-[1px] hover:border-accent/35 hover:shadow-card",
              disabled && "cursor-not-allowed opacity-60",
            )}
            disabled={disabled}
            onClick={() => onToggle(app.id)}
          >
            <span
              className={cn(
                "absolute top-2 right-2 inline-flex size-[20px] shrink-0 items-center justify-center rounded-full border-[1.5px] transition-[background-color,border-color,color] duration-[140ms] ease-out",
                selected
                  ? "border-transparent bg-accent-fill text-on-accent"
                  : "border-label-2/50 bg-bg-cell text-transparent",
              )}
              aria-hidden="true"
            >
              <Check size={12} strokeWidth={3} />
            </span>

            {app.iconDataUrl ? (
              <img
                src={app.iconDataUrl}
                alt=""
                aria-hidden="true"
                draggable={false}
                className="size-12 shrink-0 rounded-[13px] object-contain drop-shadow-sm"
              />
            ) : (
              <span
                className={cn(
                  "inline-flex size-12 shrink-0 items-center justify-center rounded-[13px] text-[19px] leading-none font-bold",
                  tileState,
                )}
                aria-hidden="true"
              >
                {monogram(app.name)}
              </span>
            )}

            <span className="max-w-full truncate text-body font-semibold">
              {app.name}
            </span>
            {app.confidence === "candidate" ? (
              <span className="absolute inset-x-2 bottom-2 flex justify-center">
                <span className={candidateHint}>
                  <AlertTriangle size={12} strokeWidth={2} aria-hidden="true" />
                  疑似 · 勾选确认
                </span>
              </span>
            ) : null}
          </Button>
        );
      })}
    </div>
  );
}
