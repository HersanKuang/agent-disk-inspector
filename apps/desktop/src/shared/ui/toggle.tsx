import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";
import { cn } from "@/shared/lib/utils";
import { Toggle as TogglePrimitive } from "radix-ui";

const toggleVariants = cva(
  "inline-flex min-h-7 cursor-pointer items-center justify-center gap-[5px] rounded-pill border-0 bg-transparent px-[10px] text-subhead font-semibold whitespace-nowrap text-label-2 transition-[background-color,color,box-shadow] duration-[140ms] ease-out hover:text-label disabled:cursor-not-allowed disabled:opacity-[0.48] data-[state=on]:bg-bg-cell data-[state=on]:text-accent-text data-[state=on]:shadow-card [&_svg]:pointer-events-none [&_svg]:shrink-0",
  {
    variants: {
      variant: {
        default: "bg-transparent",
        outline:
          "border-[0.5px] border-separator bg-transparent hover:bg-fill-2",
      },
      size: {
        default: "min-w-7",
        sm: "min-w-6 px-2",
        lg: "min-h-8 min-w-8 px-3",
      },
    },
    defaultVariants: {
      variant: "default",
      size: "default",
    },
  },
);

function Toggle({
  className,
  variant,
  size,
  ...props
}: React.ComponentProps<typeof TogglePrimitive.Root> &
  VariantProps<typeof toggleVariants>) {
  return (
    <TogglePrimitive.Root
      data-slot="toggle"
      className={cn(toggleVariants({ variant, size, className }))}
      {...props}
    />
  );
}

export { Toggle, toggleVariants };
