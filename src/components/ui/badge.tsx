import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";
import { cn } from "@/lib/utils";

const badgeVariants = cva(
  "inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-semibold tracking-wide transition-colors",
  {
    variants: {
      variant: {
        default: "bg-accent text-accent-foreground border border-accent-glow/25",
        secondary: "bg-surface-raised text-muted-foreground border border-border",
        outline: "border border-border-strong text-foreground",
        success: "bg-success-bg text-success border border-success/30",
        warning: "bg-warning-bg text-warning border border-warning/30",
        destructive: "bg-destructive-bg text-destructive border border-destructive/30",
      },
    },
    defaultVariants: {
      variant: "default",
    },
  },
);

export interface BadgeProps
  extends React.HTMLAttributes<HTMLSpanElement>,
    VariantProps<typeof badgeVariants> {}

export function Badge({ className, variant, ...props }: BadgeProps) {
  return <span className={cn(badgeVariants({ variant }), className)} {...props} />;
}
