import { Checkbox } from "@/shared/ui/checkbox";
import { cn } from "@/shared/lib/utils";

interface SelectionCheckboxProps {
  checked: boolean;
  indeterminate: boolean;
  disabled: boolean;
  label: string;
  onChange: (checked: boolean) => void;
}

export function SelectionCheckbox({
  checked,
  indeterminate,
  disabled,
  label,
  onChange,
}: SelectionCheckboxProps) {
  return (
    <span
      className={cn(
        "inline-flex size-7 items-center justify-center rounded-[7px] transition-colors duration-[140ms] ease-out",
        disabled ? "cursor-not-allowed" : "cursor-pointer hover:bg-fill-2",
      )}
    >
      <Checkbox
        checked={indeterminate ? "indeterminate" : checked}
        disabled={disabled}
        aria-label={label}
        onCheckedChange={(next) => onChange(next === true)}
        className="before:absolute before:-inset-1.5 before:content-['']"
      />
    </span>
  );
}
