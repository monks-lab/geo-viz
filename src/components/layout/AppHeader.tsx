import {
  ArrowLeftRight,
  Database,
  Map as MapIcon,
  Moon,
  Search,
  Settings,
  Sun,
  Upload,
  Zap,
} from "lucide-react";
import type { AppView } from "@/api/types";
import { AnimatedTabs, type AnimatedTabItem } from "@/components/aceternity/AnimatedTabs";
import { Button } from "@/components/ui/button";
import { cn, prefersReducedMotion, resolveEffectiveTheme } from "@/lib/utils";
import { useGeoStore } from "@/store/useGeoStore";

function getCommandShortcutLabel(): string {
  if (typeof navigator === "undefined") return "Ctrl+K";
  const platform = navigator.platform || navigator.userAgent || "";
  return /Mac|iPhone|iPad|iPod/i.test(platform) ? "⌘K" : "Ctrl+K";
}

export function AppHeader() {
  const activeView = useGeoStore((s) => s.activeView);
  const setActiveView = useGeoStore((s) => s.setActiveView);
  const setImportModalOpen = useGeoStore((s) => s.setImportModalOpen);
  const setCommandPaletteOpen = useGeoStore((s) => s.setCommandPaletteOpen);
  const toggleThemeQuick = useGeoStore((s) => s.toggleThemeQuick);
  const settings = useGeoStore((s) => s.settings);
  const tabsCount = useGeoStore((s) => s.tabs.length);

  const reducedMotion = prefersReducedMotion(settings.animations);
  const isDark = resolveEffectiveTheme(settings.theme) === "dark";
  const shortcutLabel = getCommandShortcutLabel();
  const isSettingsActive = activeView === "settings";

  const navTabs: AnimatedTabItem<AppView>[] = [
    { id: "map", label: "Map Studio", icon: <MapIcon className="h-3.5 w-3.5" /> },
    {
      id: "tools",
      label: "Spatial Tools",
      icon: <Zap className="h-3.5 w-3.5" />,
      badge: tabsCount > 0 ? tabsCount : undefined,
    },
    { id: "database", label: "SQL & Data", icon: <Database className="h-3.5 w-3.5" /> },
    { id: "converter", label: "Converter", icon: <ArrowLeftRight className="h-3.5 w-3.5" /> },
  ];

  return (
    <header
      role="banner"
      className="flex h-12 shrink-0 items-center justify-between gap-3 border-b border-border bg-card px-3.5 select-none"
    >
      {/* Brand */}
      <div className="flex items-center gap-2">
        <img
          src="/logo.png"
          alt="GeoViz"
          width={28}
          height={28}
          className="h-7 w-7 shrink-0 rounded-lg object-contain shadow-xs"
        />
        <span className="text-sm font-bold tracking-tight text-foreground">GeoViz</span>
      </div>

      {/* Primary Animated Navigation */}
      <div className="overflow-x-auto">
        <AnimatedTabs
          mode="nav"
          ariaLabel="Main navigation"
          tabs={navTabs}
          activeId={activeView}
          layoutId="app-main-nav"
          onSelect={setActiveView}
          reducedMotion={reducedMotion}
        />
      </div>

      {/* Compact Actions */}
      <div className="flex items-center gap-1.5">
        <Button
          variant="secondary"
          size="sm"
          onClick={() => setCommandPaletteOpen(true)}
          aria-label="Open command palette"
          className="hidden sm:inline-flex gap-2 text-muted-foreground"
        >
          <Search className="h-3.5 w-3.5" />
          <span className="text-2xs">Search</span>
          <kbd className="rounded border border-border-strong bg-background px-1.5 py-0.5 font-mono text-2xs leading-none">
            {shortcutLabel}
          </kbd>
        </Button>

        <Button
          variant="ghost"
          size="icon-sm"
          onClick={() => setActiveView("settings")}
          title="Settings"
          aria-label="Open settings"
          aria-current={isSettingsActive ? "page" : undefined}
          className={cn(
            isSettingsActive &&
              "border border-border-strong bg-surface-raised text-accent-text hover:bg-surface-hover",
          )}
        >
          <Settings className="h-4 w-4" />
        </Button>

        <Button
          variant="ghost"
          size="icon-sm"
          onClick={() => void toggleThemeQuick()}
          title={isDark ? "Switch to light theme" : "Switch to dark theme"}
          aria-label="Toggle color theme"
        >
          {isDark ? <Moon className="h-4 w-4" /> : <Sun className="h-4 w-4" />}
        </Button>

        <Button
          variant="default"
          size="sm"
          onClick={() => setImportModalOpen(true)}
          aria-label="Import dataset"
        >
          <Upload className="h-3.5 w-3.5" />
          <span className="hidden md:inline">Import</span>
        </Button>
      </div>
    </header>
  );
}
