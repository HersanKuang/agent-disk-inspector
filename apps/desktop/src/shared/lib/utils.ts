import { clsx, type ClassValue } from "clsx";
import { extendTailwindMerge } from "tailwind-merge";

export const themeTextSizes = [
  "title-1",
  "title-2",
  "headline",
  "body",
  "subhead",
  "footnote",
] as const;

export const themeColors = [
  "bg-grouped",
  "bg-cell",
  "bg-elevated",
  "label",
  "label-2",
  "separator",
  "fill",
  "fill-2",
  "accent",
  "accent-fill",
  "accent-text",
  "on-accent",
  "red",
  "orange",
  "risk-safe",
  "risk-regenerable",
  "risk-review",
  "risk-protected",
  "chart-1",
  "chart-2",
  "chart-3",
  "chart-4",
  "chart-5",
  "chart-6",
  "chart-7",
  "chart-8",
  "sidebar-bg",
  "toolbar-bg",
  "overlay",
  "background",
  "foreground",
  "card",
  "card-foreground",
  "popover",
  "popover-foreground",
  "primary",
  "primary-foreground",
  "secondary",
  "secondary-foreground",
  "muted",
  "muted-foreground",
  "destructive",
  "destructive-foreground",
  "border",
  "input",
  "ring",
] as const;

const twMerge = extendTailwindMerge({
  extend: {
    theme: {
      text: [...themeTextSizes],
      color: [...themeColors],
      ease: ["standard"],
    },
  },
});

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}
