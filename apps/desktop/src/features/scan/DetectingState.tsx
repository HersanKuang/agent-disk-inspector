import { ScanSearch } from "lucide-react";

export function DetectingState() {
  return (
    <section
      className="flex flex-1 flex-col items-center justify-center gap-4 text-center"
      role="status"
      aria-labelledby="detecting-title"
    >
      <div
        className="relative flex size-16 items-center justify-center rounded-[20px] bg-macaron-lilac shadow-card"
        aria-hidden="true"
      >
        <span className="absolute inset-[6px] rounded-[15px] bg-bg-cell" />
        <svg
          className="absolute inset-0 size-full animate-spin text-accent [animation-duration:1.2s] motion-reduce:animate-none"
          viewBox="0 0 56 56"
          fill="none"
        >
          <circle
            cx="28"
            cy="28"
            r="25"
            stroke="currentColor"
            strokeOpacity="0.18"
            strokeWidth="3"
          />
          <circle
            cx="28"
            cy="28"
            r="25"
            pathLength="100"
            stroke="currentColor"
            strokeWidth="3"
            strokeLinecap="round"
            strokeDasharray="30 70"
          />
        </svg>
        <ScanSearch
          className="relative text-accent-text"
          size={19}
          strokeWidth={1.9}
        />
      </div>
      <div className="flex max-w-[340px] flex-col items-center gap-1">
        <h2
          id="detecting-title"
          className="text-title-2 font-semibold tracking-[-0.015em]"
        >
          正在识别本机 Agent 应用
        </h2>
      </div>
    </section>
  );
}
