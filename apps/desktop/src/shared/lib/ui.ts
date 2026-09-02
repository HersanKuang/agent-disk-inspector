export const cardSurface =
  "rounded-lg border border-separator bg-bg-cell shadow-card";

// 所有页面的内边距统一：页面外 gutter 由 app/App.tsx 主内容区统一提供 p-6（24px），
// 工具栏水平 gutter 同为 px-6，各页面根节点不再自行添加或覆盖外层内边距。
// 页面内各区块沿用同一套内边距：卡片 p-5，提示条 px-5 py-4，列表表头与列表行 px-5 py-3，
// 空状态 px-6 py-8，章节标题左右 2px 对齐卡片描边。
export const pagePadding = "p-6";
export const cardPadding = "p-5";
export const bannerPadding = "px-5 py-4";
export const listRowPadding = "px-5 py-3";
export const emptyStatePadding = "px-6 py-8";
export const sectionHeadingPadding = "px-[2px]";

// 页面与区块标题层级统一：标题、说明、计数在宽窄窗口下保持一致的对齐与换行行为。
// 页面容器统一铺满主内容区：不使用 mx-auto / max-w-* 居中收窄，
// 也不预留左右滚动条沟槽，避免在页面统一内边距之外额外增加左右距离。
export const pageStack = "flex w-full min-w-0 flex-1 flex-col gap-5";
export const pageStackNarrow = pageStack;
export const pageStackWide = pageStack;
export const sectionHeading =
  "flex flex-wrap items-end justify-between gap-3 " + sectionHeadingPadding;
export const sectionTitle =
  "flex items-center gap-2 text-title-2 leading-tight font-semibold tracking-[-0.015em] text-label before:block before:h-[15px] before:w-[4px] before:shrink-0 before:rounded-pill before:bg-linear-to-b before:from-accent before:to-chart-5 before:content-['']";
export const sectionDescription = "mt-[3px] text-subhead text-label-2";
export const sectionCount = "flex-none text-subhead text-label-2 tabular-nums";
export const listDivider = "divide-y-[0.5px] divide-separator border-separator";
export const listHeaderRow =
  "border-b border-separator bg-surface-lilac text-body font-semibold text-label-2";

export const buttonBase =
  "inline-flex min-h-8 cursor-pointer items-center justify-center gap-[6px] rounded-sm border-0 px-3 text-body font-semibold whitespace-nowrap transition-[background-color,color,opacity,filter,transform,box-shadow] duration-[140ms] ease-out enabled:active:scale-[0.985] disabled:cursor-not-allowed disabled:opacity-[0.48]";

export const buttonPrimary = `${buttonBase} bg-linear-to-b from-accent-fill to-accent-fill-2 text-on-accent shadow-accent enabled:hover:brightness-[1.06]`;

export const buttonSecondary = `${buttonBase} bg-fill-2 text-label enabled:hover:bg-fill`;

// 胶囊标签统一规格：24px 高、11px 字号、13px 图标。
// 图标与文字都放入 13px 高的居中盒（tagIcon / tagText），
// 视觉高度一致并在胶囊内垂直居中；列表中同一列 Tag 固定 24px 高。
export const tagBase =
  "inline-flex h-6 shrink-0 items-center gap-[5px] rounded-pill bg-fill-2 px-2 text-footnote leading-none whitespace-nowrap";

export const tagText = "inline-flex h-[13px] min-w-0 items-center leading-none";

export const tagIcon =
  "inline-flex h-[13px] shrink-0 items-center justify-center";

export const tagIconSize = 13;
