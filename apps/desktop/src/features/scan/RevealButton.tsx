import { FolderOpen } from "lucide-react";
import { Button } from "@/shared/ui/button";

interface RevealButtonProps {
  path: string;
  onReveal: () => void;
}

export function RevealButton({ path, onReveal }: RevealButtonProps) {
  return (
    <Button
      variant="ghost"
      size="sm"
      className="shrink-0 gap-[6px] px-2 text-footnote font-medium text-label-2"
      aria-label={`在访达中显示 ${path}`}
      onClick={onReveal}
    >
      <FolderOpen size={13} strokeWidth={1.8} aria-hidden="true" />
      在访达中显示
    </Button>
  );
}
