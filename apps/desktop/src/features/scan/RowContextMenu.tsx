import {
  useEffect,
  useRef,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import { createPortal } from "react-dom";
import { Copy, FolderOpen } from "lucide-react";
import { Button } from "@/shared/ui/button";
import { clampMenuPosition } from "./menuPosition";

export interface RowContextMenuState {
  nodeId: string;
  path: string;
  x: number;
  y: number;
}

interface RowContextMenuProps {
  menu: RowContextMenuState;
  label?: string;
  onReveal: (nodeId: string) => void;
  onCopyPath: (path: string) => void;
  onClose: () => void;
}

const MENU_WIDTH = 176;
const MENU_HEIGHT = 80;

const itemClass =
  "h-8 w-full justify-start gap-2 rounded-[7px] px-2 text-body font-normal text-label";

export function RowContextMenu({
  menu,
  label = "扫描明细操作",
  onReveal,
  onCopyPath,
  onClose,
}: RowContextMenuProps) {
  const menuRef = useRef<HTMLDivElement>(null);
  const position = clampMenuPosition(
    menu.x,
    menu.y,
    MENU_WIDTH,
    MENU_HEIGHT,
    window.innerWidth,
    window.innerHeight,
  );

  useEffect(() => {
    const menuEl = menuRef.current;
    const previousFocus = document.activeElement;
    let restoreFocus = true;
    const firstItem =
      menuEl?.querySelector<HTMLButtonElement>('[role="menuitem"]');
    firstItem?.focus();

    const handlePointerDown = (event: PointerEvent) => {
      if (menuEl && !menuEl.contains(event.target as Node)) {
        restoreFocus = false;
        onClose();
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
      }
    };
    const handleDismiss = () => {
      restoreFocus = false;
      onClose();
    };

    document.addEventListener("pointerdown", handlePointerDown, true);
    document.addEventListener("keydown", handleKeyDown);
    document.addEventListener("scroll", handleDismiss, true);
    window.addEventListener("blur", handleDismiss);
    window.addEventListener("resize", handleDismiss);

    return () => {
      document.removeEventListener("pointerdown", handlePointerDown, true);
      document.removeEventListener("keydown", handleKeyDown);
      document.removeEventListener("scroll", handleDismiss, true);
      window.removeEventListener("blur", handleDismiss);
      window.removeEventListener("resize", handleDismiss);
      if (
        restoreFocus &&
        previousFocus instanceof HTMLElement &&
        previousFocus.isConnected
      ) {
        previousFocus.focus();
      }
    };
  }, [onClose]);

  const handleMenuKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const items = Array.from(
      menuRef.current?.querySelectorAll<HTMLButtonElement>(
        '[role="menuitem"]',
      ) ?? [],
    );
    if (items.length === 0) return;
    const currentIndex = items.indexOf(
      document.activeElement as HTMLButtonElement,
    );
    const delta = event.key === "ArrowDown" ? 1 : -1;
    const nextIndex = (currentIndex + delta + items.length) % items.length;
    items[nextIndex]?.focus();
  };

  return createPortal(
    <div
      ref={menuRef}
      role="menu"
      tabIndex={-1}
      aria-label={label}
      className="fixed z-50 min-w-44 rounded-md border-[0.5px] border-separator bg-bg-cell p-1 shadow-lg"
      style={{ left: position.left, top: position.top }}
      onContextMenu={(event) => event.preventDefault()}
      onKeyDown={handleMenuKeyDown}
    >
      <Button
        variant="ghost"
        role="menuitem"
        className={itemClass}
        onClick={() => {
          onReveal(menu.nodeId);
          onClose();
        }}
      >
        <FolderOpen size={14} strokeWidth={1.8} aria-hidden="true" />
        在访达中显示
      </Button>
      <Button
        variant="ghost"
        role="menuitem"
        className={itemClass}
        onClick={() => {
          onCopyPath(menu.path);
          onClose();
        }}
      >
        <Copy size={14} strokeWidth={1.8} aria-hidden="true" />
        复制路径
      </Button>
    </div>,
    document.body,
  );
}
