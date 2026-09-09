import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";
import { bannerPadding } from "@/shared/lib/ui";
import { cn } from "@/shared/lib/utils";

const alertVariants = cva(
  `relative flex min-h-10 w-full min-w-0 items-center gap-3 overflow-hidden rounded-lg border border-separator bg-bg-cell text-body text-label shadow-card before:absolute before:inset-y-0 before:left-0 before:w-[4px] before:content-[''] ${bannerPadding}`,
  {
    variants: {
      variant: {
        default: "bg-surface-lilac before:bg-accent",
        info: "bg-surface-sky before:bg-accent",
        warning: "bg-surface-butter before:bg-orange",
        destructive: "bg-surface-pink before:bg-red",
        success: "bg-surface-mint before:bg-risk-safe",
      },
    },
    defaultVariants: {
      variant: "default",
    },
  },
);

function Alert({
  className,
  variant,
  ...props
}: React.ComponentProps<"div"> & VariantProps<typeof alertVariants>) {
  return (
    <div
      data-slot="alert"
      role="alert"
      className={cn(alertVariants({ variant }), className)}
      {...props}
    />
  );
}

function AlertIcon({ className, ...props }: React.ComponentProps<"span">) {
  return (
    <span
      data-slot="alert-icon"
      className={cn(
        "inline-flex size-[30px] shrink-0 items-center justify-center rounded-[10px] bg-bg-cell/80",
        className,
      )}
      {...props}
    />
  );
}

function AlertBody({ className, ...props }: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="alert-body"
      className={cn("flex min-w-0 flex-1 flex-col gap-[2px]", className)}
      {...props}
    />
  );
}

function AlertTitle({ className, ...props }: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="alert-title"
      className={cn("text-headline font-semibold", className)}
      {...props}
    />
  );
}

function AlertDescription({
  className,
  ...props
}: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="alert-description"
      className={cn("text-subhead text-label-2", className)}
      {...props}
    />
  );
}

export { Alert, AlertIcon, AlertBody, AlertTitle, AlertDescription };
