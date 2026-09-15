import { CircleAlert, LockKeyhole, RefreshCw, ShieldCheck } from "lucide-react";
import { Badge } from "@/shared/ui/badge";
import { cn } from "@/shared/lib/utils";
import type { RiskLevel } from "@/entities/types";
import { riskLabels } from "@/shared/lib/format";
import { tagIcon, tagIconSize, tagText } from "@/shared/lib/ui";

const icons = {
  safe: ShieldCheck,
  regenerable: RefreshCw,
  review: CircleAlert,
  protected: LockKeyhole,
} satisfies Record<RiskLevel, typeof ShieldCheck>;

const riskTones = {
  safe: "bg-risk-safe/12 text-risk-safe",
  regenerable: "bg-risk-regenerable/12 text-risk-regenerable",
  review: "bg-risk-review/12 text-risk-review",
  protected: "bg-risk-protected/14 text-risk-protected",
} satisfies Record<RiskLevel, string>;

interface RiskBadgeProps {
  risk: RiskLevel;
  className?: string;
}

export function RiskBadge({ risk, className = "" }: RiskBadgeProps) {
  const Icon = icons[risk];
  return (
    <Badge
      variant="muted"
      className={cn("font-semibold", riskTones[risk], className)}
    >
      <span className={cn(tagIcon, "text-current")} aria-hidden="true">
        <Icon size={tagIconSize} strokeWidth={2} />
      </span>
      <span className={tagText}>{riskLabels[risk]}</span>
    </Badge>
  );
}
