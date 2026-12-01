export interface MapViewport {
  width: number;
  height: number;
}

/**
 * 尚未测量到真实画布尺寸时的退路：沿用原先 11:5 的默认比例，
 * 避免首帧把“还没量到”误判成“没有色块”。
 */
export const FALLBACK_MAP_VIEWPORT: MapViewport = {
  width: 1100,
  height: 500,
};

/** 把测量值规范为整数像素；宽高无效（未挂载、被隐藏或为 0）时退回默认视口。 */
export function resolveMapViewport(width: number, height: number): MapViewport {
  const roundedWidth = Math.round(width);
  const roundedHeight = Math.round(height);
  if (
    !Number.isFinite(roundedWidth) ||
    !Number.isFinite(roundedHeight) ||
    roundedWidth < 1 ||
    roundedHeight < 1
  ) {
    return FALLBACK_MAP_VIEWPORT;
  }
  return { width: roundedWidth, height: roundedHeight };
}

export interface TileLabelVisibility {
  showName: boolean;
  showBytes: boolean;
}

/** 色块文字门槛：按真实渲染像素判断，只在放得下时显示名称与占用。 */
export function getTileLabelVisibility(
  width: number,
  height: number,
): TileLabelVisibility {
  return {
    showName: width >= 64 && height >= 30,
    showBytes: width >= 96 && height >= 48,
  };
}
