import * as React from "react";
import { GripVertical, X } from "lucide-react";
import { cn } from "@/lib/utils";

interface CompareCurtainProps {
  position: number; // 0..100 percentage
  onPositionChange: (pct: number) => void;
  leftLabel: string;
  rightLabel: string;
  onClose: () => void;
  className?: string;
}

/**
 * Aceternity Compare-inspired draggable split-screen curtain overlaid on the
 * 2D map viewport so users can swipe cleanly between two layers or basemaps.
 */
export function CompareCurtain({
  position,
  onPositionChange,
  leftLabel,
  rightLabel,
  onClose,
  className,
}: CompareCurtainProps) {
  const containerRef = React.useRef<HTMLDivElement>(null);
  const draggingRef = React.useRef(false);

  const updateFromClientX = React.useCallback(
    (clientX: number) => {
      const rect = containerRef.current?.getBoundingClientRect();
      if (!rect || rect.width <= 0) return;
      const pct = Math.min(95, Math.max(5, ((clientX - rect.left) / rect.width) * 100));
      onPositionChange(pct);
    },
    [onPositionChange],
  );

  React.useEffect(() => {
    const onMove = (e: PointerEvent) => {
      if (!draggingRef.current) return;
      updateFromClientX(e.clientX);
    };
    const onUp = () => {
      draggingRef.current = false;
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, [updateFromClientX]);

  return (
    <div
      ref={containerRef}
      className={cn("pointer-events-none absolute inset-0 z-[450]", className)}
      aria-label="Layer swipe compare"
    >
      {/* Left / Right Labels — positioned at bottom-20 so they never collide with top-left map tools */}
      <div className="pointer-events-auto absolute bottom-20 left-3 flex items-center gap-2">
        <span className="rounded-md border border-border-strong bg-card/90 px-2 py-1 text-2xs font-semibold text-foreground shadow backdrop-blur-md">
          Left: {leftLabel}
        </span>
      </div>
      <div className="pointer-events-auto absolute bottom-20 right-3 flex items-center gap-1.5">
        <span className="rounded-md border border-border-strong bg-card/90 px-2 py-1 text-2xs font-semibold text-foreground shadow backdrop-blur-md">
          Right: {rightLabel}
        </span>
        <button
          type="button"
          onClick={onClose}
          aria-label="Exit compare mode"
          className="rounded-md border border-border-strong bg-card/90 p-1 text-muted-foreground hover:text-foreground shadow backdrop-blur-md cursor-pointer"
        >
          <X className="h-3.5 w-3.5" />
        </button>
      </div>

      {/* Vertical Glowing Divider */}
      <div
        style={{ left: `${position}%` }}
        className="pointer-events-auto absolute bottom-7 top-0 -translate-x-1/2 cursor-ew-resize select-none"
        onPointerDown={(e) => {
          draggingRef.current = true;
          updateFromClientX(e.clientX);
        }}
        role="slider"
        aria-label="Swipe divider position"
        aria-valuemin={5}
        aria-valuemax={95}
        aria-valuenow={Math.round(position)}
        tabIndex={0}
        onKeyDown={(e) => {
          if (e.key === "ArrowLeft") onPositionChange(Math.max(5, position - 3));
          if (e.key === "ArrowRight") onPositionChange(Math.min(95, position + 3));
        }}
      >
        <div className="mx-auto h-full w-0.5 bg-accent-glow shadow-[0_0_12px_var(--accent-glow)]" />
        <div className="absolute left-1/2 top-1/2 flex h-9 w-6 -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full border border-accent-glow bg-card text-accent-glow shadow-lg">
          <GripVertical className="h-3.5 w-3.5" />
        </div>
      </div>
    </div>
  );
}
