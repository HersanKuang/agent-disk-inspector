import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";
import { Slot } from "radix-ui";
import { cn } from "@/shared/lib/utils";

const buttonVariants = cva(
  "inline-flex shrink-0 cursor-pointer items-center justify-center gap-[6px] rounded-sm border-0 text-body font-semibold whitespace-nowrap transition-[background-color,color,opacity,filter,transform] duration-[140ms] ease-out enabled:active:scale-[0.985] disabled:cursor-not-allowed disabled:opacity-[0.48] [&_svg]:pointer-events-none [&_svg]:shrink-0",
  {
    variants: {
      variant: {
        default:
          "bg-linear-to-b from-accent-fill to-accent-fill-2 text-on-accent shadow-accent enabled:hover:brightness-[1.06]",
        secondary: "bg-fill-2 text-label enabled:hover:bg-fill",
        outline:
          "border border-separator bg-bg-cell text-label enabled:hover:bg-surface-lilac",
        ghost:
          "bg-transparent text-label-2 enabled:hover:bg-fill-2 enabled:hover:text-label",
        destructive: "bg-red text-on-accent enabled:hover:brightness-[1.06]",
        link: "bg-transparent px-0 text-accent-text underline-offset-4 enabled:hover:underline",
        unstyled: "bg-transparent font-normal enabled:active:scale-100",
      },
      size: {
        default: "min-h-8 px-3",
        sm: "min-h-7 px-2.5 text-subhead",
        lg: "min-h-9 px-4",
        icon: "size-7 min-h-0 p-0",
        "icon-sm": "size-6 min-h-0 p-0",
        "icon-lg": "size-8 min-h-0 p-0",
      },
    },
    defaultVariants: {
      variant: "default",
      size: "default",
    },
  },
);

function Button({
  className,
  variant = "default",
  size = "default",
  asChild = false,
  ...props
}: React.ComponentProps<"button"> &
  VariantProps<typeof buttonVariants> & {
    asChild?: boolean;
  }) {
  const Comp = asChild ? Slot.Root : "button";

  return (
    <Comp
      data-slot="button"
      data-variant={variant}
      data-size={size}
      className={cn(buttonVariants({ variant, size, className }))}
      {...props}
    />
  );
}

export { Button, buttonVariants };
