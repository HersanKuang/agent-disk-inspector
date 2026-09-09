import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";
import { Slot } from "radix-ui";
import { tagBase, tagText } from "@/shared/lib/ui";
import { cn } from "@/shared/lib/utils";

const badgeVariants = cva(`${tagBase} w-fit border-0 font-semibold`, {
  variants: {
    variant: {
      default: "bg-accent/12 text-accent-text",
      secondary: "bg-macaron-lilac text-label",
      muted: "bg-fill-2 text-label-2",
      outline: "border border-separator bg-transparent text-label-2",
      success: "bg-risk-safe/12 text-risk-safe",
      warning: "bg-risk-review/12 text-risk-review",
    },
  },
  defaultVariants: {
    variant: "secondary",
  },
});

function Badge({
  className,
  variant = "secondary",
  asChild = false,
  children,
  ...props
}: React.ComponentProps<"span"> &
  VariantProps<typeof badgeVariants> & { asChild?: boolean }) {
  const Comp = asChild ? Slot.Root : "span";
  const textOnly = React.Children.toArray(children).every(
    (child) => typeof child === "string" || typeof child === "number",
  );

  return (
    <Comp
      data-slot="badge"
      data-variant={variant}
      className={cn(badgeVariants({ variant }), className)}
      {...props}
    >
      {textOnly ? <span className={tagText}>{children}</span> : children}
    </Comp>
  );
}

export { Badge, badgeVariants };
