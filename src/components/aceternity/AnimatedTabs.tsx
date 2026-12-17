import * as React from "react";
import { motion } from "motion/react";
import { X } from "lucide-react";
import { cn } from "@/lib/utils";

export interface AnimatedTabItem<T extends string = string> {
  id: T;
  label: string;
  icon?: React.ReactNode;
  badge?: string | number;
  closable?: boolean;
}

interface AnimatedTabsProps<T extends string = string> {
  tabs: AnimatedTabItem<T>[];
  activeId: T;
  layoutId: string;
  onSelect: (id: T) => void;
  onClose?: (id: T) => void;
  className?: string;
  size?: "sm" | "md";
  mode?: "tabs" | "nav";
  ariaLabel?: string;
  reducedMotion?: boolean;
}

export function AnimatedTabs<T extends string = string>({
  tabs,
  activeId,
  layoutId,
  onSelect,
  onClose,
  className,
  size = "md",
  mode = "tabs",
  ariaLabel,
  reducedMotion = false,
}: AnimatedTabsProps<T>) {
  const buttonRefs = React.useRef<Array<HTMLButtonElement | null>>([]);
  const isNav = mode === "nav";

  const handleTabKeyDown = (e: React.KeyboardEvent<HTMLButtonElement>, idx: number) => {
    if (isNav || tabs.length <= 1) return;

    let nextIdx: number | null = null;
    if (e.key === "ArrowRight") {
      nextIdx = (idx + 1) % tabs.length;
    } else if (e.key === "ArrowLeft") {
      nextIdx = (idx - 1 + tabs.length) % tabs.length;
    } else if (e.key === "Home") {
      nextIdx = 0;
    } else if (e.key === "End") {
      nextIdx = tabs.length - 1;
    }

    if (nextIdx !== null) {
      e.preventDefault();
      const target = tabs[nextIdx];
      if (target) {
        onSelect(target.id);
        buttonRefs.current[nextIdx]?.focus();
      }
    }
  };

  const containerClass = cn(
    "inline-flex items-center gap-0.5 rounded-lg border border-border bg-background/80 p-0.5",
    className,
  );

  const content = tabs.map((tab, idx) => {
    const isActive = tab.id === activeId;
    return (
      <div key={tab.id} className="relative flex items-center">
        <button
          ref={(el) => {
            buttonRefs.current[idx] = el;
          }}
          type="button"
          role={isNav ? undefined : "tab"}
          aria-selected={isNav ? undefined : isActive}
          aria-current={isNav && isActive ? "page" : undefined}
          tabIndex={isNav ? undefined : isActive ? 0 : -1}
          onKeyDown={(e) => handleTabKeyDown(e, idx)}
          onClick={() => onSelect(tab.id)}
          className={cn(
            "relative z-10 flex items-center gap-1.5 rounded-md font-medium transition-colors cursor-pointer whitespace-nowrap",
            size === "sm" ? "px-2.5 py-1 text-2xs" : "px-3 py-1.5 text-xs",
            tab.closable && "pr-6",
            isActive
              ? "text-foreground"
              : "text-muted-foreground hover:text-foreground",
          )}
        >
          {isActive && (
            <motion.span
              layoutId={layoutId}
              transition={
                reducedMotion
                  ? { duration: 0 }
                  : { type: "spring", stiffness: 420, damping: 34 }
              }
              className="absolute inset-0 -z-10 rounded-md border border-border-strong/70 bg-surface-raised shadow-xs"
            />
          )}
          {tab.icon && (
            <span className={cn(isActive ? "text-accent-text" : "text-muted-foreground")}>
              {tab.icon}
            </span>
          )}
          <span>{tab.label}</span>
          {tab.badge !== undefined && (
            <span className="rounded bg-accent px-1.5 py-0.2 font-mono text-2xs font-semibold text-accent-text">
              {tab.badge}
            </span>
          )}
        </button>
        {tab.closable && onClose && (
          <button
            type="button"
            aria-label={`Close ${tab.label}`}
            onClick={(e) => {
              e.stopPropagation();
              onClose(tab.id);
            }}
            className="absolute right-1 z-20 rounded p-0.5 text-muted-foreground hover:bg-surface-hover hover:text-destructive cursor-pointer"
          >
            <X className="h-3 w-3" />
          </button>
        )}
      </div>
    );
  });

  if (isNav) {
    return (
      <nav aria-label={ariaLabel ?? "Main navigation"} className={containerClass}>
        {content}
      </nav>
    );
  }

  return (
    <div role="tablist" aria-label={ariaLabel} className={containerClass}>
      {content}
    </div>
  );
}
