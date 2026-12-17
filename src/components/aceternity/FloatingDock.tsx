import * as React from "react";
import { motion } from "motion/react";
import { cn } from "@/lib/utils";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/primitives";

export interface DockItem {
  id: string;
  label: string;
  shortcut?: string;
  icon: React.ReactNode;
  active?: boolean;
  disabled?: boolean;
  separator?: boolean;
  onClick: () => void;
}

interface FloatingDockProps {
  items: DockItem[];
  className?: string;
  reducedMotion?: boolean;
}

export function FloatingDock({ items, className, reducedMotion = false }: FloatingDockProps) {
  return (
    <motion.nav
      aria-label="Map tools dock"
      initial={reducedMotion ? false : { opacity: 0, y: 12 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.2, ease: [0.16, 1, 0.3, 1] }}
      className={cn(
        "flex items-center gap-1 rounded-2xl border border-border-strong/90 bg-card/90 px-2 py-1.5 shadow-2xl backdrop-blur-md",
        className,
      )}
    >
      {items.map((item, idx) => (
        <React.Fragment key={item.id}>
          {item.separator && idx > 0 && (
            <span aria-hidden="true" className="mx-0.5 h-5 w-px shrink-0 bg-border-strong/80" />
          )}
          <DockIconButton item={item} reducedMotion={reducedMotion} />
        </React.Fragment>
      ))}
    </motion.nav>
  );
}

function DockIconButton({
  item,
  reducedMotion,
}: {
  item: DockItem;
  reducedMotion: boolean;
}) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <motion.button
          type="button"
          disabled={item.disabled}
          onClick={item.onClick}
          aria-label={item.label}
          aria-pressed={item.active}
          whileTap={reducedMotion ? undefined : { scale: 0.94 }}
          className={cn(
            "relative flex h-[34px] w-[34px] shrink-0 items-center justify-center rounded-xl border transition-colors cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed",
            item.active
              ? "border-accent-glow/60 bg-primary text-primary-foreground shadow-sm"
              : "border-transparent bg-surface-raised/80 text-foreground hover:border-border-strong hover:bg-surface-hover",
          )}
        >
          {item.icon}
          {item.active && (
            <span className="absolute -bottom-1 h-1 w-1 rounded-full bg-accent-glow" />
          )}
        </motion.button>
      </TooltipTrigger>
      <TooltipContent side="top" sideOffset={8}>
        <span className="font-medium">{item.label}</span>
        {item.shortcut && (
          <kbd className="ml-1.5 rounded border border-border bg-surface-raised px-1 py-0.5 font-mono text-2xs text-muted-foreground">
            {item.shortcut}
          </kbd>
        )}
      </TooltipContent>
    </Tooltip>
  );
}
