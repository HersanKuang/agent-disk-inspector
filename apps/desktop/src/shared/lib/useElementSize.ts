import { useLayoutEffect, useState } from "react";

export interface ElementSize {
  width: number;
  height: number;
}

const EMPTY_SIZE: ElementSize = { width: 0, height: 0 };

/**
 * 以布局像素（整数）跟踪元素内容盒尺寸。
 * 用 useLayoutEffect 在首次绘制前完成测量，并随元素尺寸变化持续更新，
 * 供需要按实际可用空间计算布局的可视化使用。
 */
export function useElementSize(element: HTMLElement | null): ElementSize {
  const [size, setSize] = useState<ElementSize>(EMPTY_SIZE);

  useLayoutEffect(() => {
    if (!element) return;
    const apply = (width: number, height: number) => {
      const nextWidth = Math.round(width);
      const nextHeight = Math.round(height);
      setSize((previous) =>
        previous.width === nextWidth && previous.height === nextHeight
          ? previous
          : { width: nextWidth, height: nextHeight },
      );
    };
    const bounds = element.getBoundingClientRect();
    apply(bounds.width, bounds.height);
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver((entries) => {
      const entry = entries[entries.length - 1];
      if (!entry) return;
      apply(entry.contentRect.width, entry.contentRect.height);
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [element]);

  return size;
}
