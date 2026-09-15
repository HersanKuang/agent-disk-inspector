import type { LucideIcon } from "lucide-react";
import { Button } from "@/shared/ui/button";
import { Card } from "@/shared/ui/card";
import { emptyStatePadding } from "@/shared/lib/ui";
import { cn } from "@/shared/lib/utils";

interface EmptyStateProps {
  icon: LucideIcon;
  title: string;
  description: string;
  actionLabel?: string;
  onAction?: () => void;
  className?: string;
}

export function EmptyState({
  icon: Icon,
  title,
  description,
  actionLabel,
  onAction,
  className,
}: EmptyStateProps) {
  return (
    <Card
      className={cn(
        `items-center gap-0 bg-linear-to-b from-bg-cell to-surface-lilac py-0 text-center ${emptyStatePadding}`,
        className,
      )}
    >
      <span
        className="inline-flex size-12 items-center justify-center rounded-[14px] bg-macaron-lilac text-accent-text shadow-card"
        aria-hidden="true"
      >
        <Icon size={22} strokeWidth={1.8} />
      </span>
      <h2 className="mt-3 text-headline font-semibold">{title}</h2>
      <p className="mt-1.5 max-w-[480px] text-body leading-relaxed text-label-2">
        {description}
      </p>
      {actionLabel && onAction ? (
        <Button className="mt-4" onClick={onAction}>
          {actionLabel}
        </Button>
      ) : null}
    </Card>
  );
}
