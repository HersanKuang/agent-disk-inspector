import {
  ChartColumn,
  HardDrive,
  History,
  Info,
  Map as MapIcon,
  TrendingUp,
} from "lucide-react";
import appIconUrl from "../../../src-tauri/icons/app-icon.svg";
import { Button } from "@/shared/ui/button";
import { cn } from "@/shared/lib/utils";
import type { PageId } from "@/entities/types";

interface SidebarProps {
  activePage: PageId;
  onNavigate: (page: PageId) => void;
}

interface NavItem {
  id: PageId;
  label: string;
  icon: typeof HardDrive;
}

interface NavGroup {
  label: string;
  items: NavItem[];
}

const navigationGroups: NavGroup[] = [
  {
    label: "检查",
    items: [
      { id: "overview", label: "空间检查", icon: HardDrive },
      { id: "ranking", label: "占用排行", icon: ChartColumn },
      { id: "map", label: "空间地图", icon: MapIcon },
    ],
  },
  {
    label: "记录",
    items: [
      { id: "trend", label: "扫描趋势", icon: TrendingUp },
      { id: "history", label: "清理记录", icon: History },
    ],
  },
];

const secondaryNavigation: NavItem[] = [
  { id: "settings", label: "关于与安全", icon: Info },
];

export function Sidebar({ activePage, onNavigate }: SidebarProps) {
  return (
    <aside
      className="sidebar-wash surface-translucent relative z-[2] flex min-w-0 flex-col border-r border-separator bg-sidebar-bg px-3 pt-8 pb-[14px] backdrop-blur-[30px] backdrop-saturate-[1.25]"
      data-tauri-drag-region
    >
      <div
        className="flex min-h-11 items-center gap-[10px] px-2 pt-1 pb-[14px] select-none"
        data-tauri-drag-region="deep"
      >
        <span
          className="inline-flex size-[32px] shrink-0 overflow-hidden rounded-[9px] shadow-card ring-1 ring-separator"
          aria-hidden="true"
        >
          <img
            src={appIconUrl}
            alt=""
            className="size-full scale-[1.2427] object-cover"
            draggable={false}
          />
        </span>
        <strong className="min-w-0 truncate text-headline font-semibold max-[960px]:text-body">
          Agent Disk Inspector
        </strong>
      </div>

      <nav
        className="scrollbar-subtle flex min-h-0 flex-1 flex-col overflow-y-auto"
        aria-label="主导航"
      >
        {navigationGroups.map((group, index) => (
          <div
            key={group.label}
            className={cn(
              "flex flex-col gap-1",
              index === 0 ? "pt-[10px]" : "pt-[18px]",
            )}
          >
            <p className="px-[10px] pb-[6px] text-footnote font-semibold tracking-[0.01em] text-label-2">
              {group.label}
            </p>
            {group.items.map((item) => (
              <SidebarItem
                key={item.id}
                item={item}
                selected={activePage === item.id}
                onNavigate={onNavigate}
              />
            ))}
          </div>
        ))}

        <div className="mt-auto flex flex-col gap-1 pt-4">
          {secondaryNavigation.map((item) => (
            <SidebarItem
              key={item.id}
              item={item}
              selected={activePage === item.id}
              onNavigate={onNavigate}
            />
          ))}
        </div>
      </nav>
    </aside>
  );
}

interface SidebarItemProps {
  item: NavItem;
  selected: boolean;
  onNavigate: (page: PageId) => void;
}

function SidebarItem({ item, selected, onNavigate }: SidebarItemProps) {
  const Icon = item.icon;
  return (
    <Button
      variant="unstyled"
      className={cn(
        "relative flex min-h-[40px] w-full items-center justify-start gap-[10px] rounded-sm px-[10px] text-left text-headline transition-[background-color,color,box-shadow] duration-[140ms] ease-out",
        selected
          ? "bg-accent/10 font-semibold text-accent-text ring-1 ring-accent/15 after:absolute after:top-1/2 after:left-0 after:h-4 after:w-[3px] after:-translate-y-1/2 after:rounded-pill after:bg-accent after:content-['']"
          : "bg-transparent font-medium text-label hover:bg-fill-2 active:bg-fill",
      )}
      aria-current={selected ? "page" : undefined}
      onClick={() => onNavigate(item.id)}
    >
      <Icon
        className={cn(
          "shrink-0",
          selected ? "text-accent-text" : "text-label-2",
        )}
        size={18}
        strokeWidth={1.9}
        aria-hidden="true"
      />
      <span className="truncate">{item.label}</span>
    </Button>
  );
}
