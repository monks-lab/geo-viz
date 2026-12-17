import * as React from "react";
import { AnimatePresence, motion, MotionConfig } from "motion/react";
import { AlertTriangle, ChevronDown, ChevronUp, X } from "lucide-react";
import { Toaster } from "sonner";
import { AppHeader } from "@/components/layout/AppHeader";
import { CommandPalette } from "@/components/layout/CommandPalette";
import { ErrorBoundary } from "@/components/layout/ErrorBoundary";
import { MapStudioView } from "@/components/map/MapStudioView";
import { ImportDialog } from "@/components/map/ImportDialog";
import { CalculationWorkspace } from "@/components/calculations/CalculationWorkspace";
import { DatabaseStudio } from "@/components/database/DatabaseStudio";
import { FormatConverterView } from "@/components/converter/FormatConverterView";
import { SettingsPage } from "@/components/settings/SettingsPage";
import { TooltipProvider } from "@/components/ui/primitives";
import { prefersReducedMotion, resolveEffectiveTheme } from "@/lib/utils";
import { useGeoStore } from "@/store/useGeoStore";

export function App() {
  const initialize = useGeoStore((s) => s.initialize);
  const activeView = useGeoStore((s) => s.activeView);
  const error = useGeoStore((s) => s.error);
  const dismissError = useGeoStore((s) => s.dismissError);
  const settings = useGeoStore((s) => s.settings);
  const [expandedForError, setExpandedForError] = React.useState<string | null>(null);
  const errorExpanded = Boolean(error && expandedForError === error);

  React.useEffect(() => {
    void initialize();
  }, [initialize]);

  // Global keyboard shortcuts (ignored when focused inside inputs/textareas/selects)
  React.useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const inEditable =
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable);

      const store = useGeoStore.getState();

      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "i") {
        e.preventDefault();
        store.setImportModalOpen(true);
        return;
      }
      if ((e.metaKey || e.ctrlKey) && e.key === ",") {
        e.preventDefault();
        store.setActiveView("settings");
        return;
      }

      if (inEditable || e.metaKey || e.ctrlKey || e.altKey) return;
      if (store.settings.single_key_shortcuts === false) return;
      if (document.querySelector('[role="dialog"], [role="alertdialog"], [role="menu"]')) return;

      switch (e.key.toLowerCase()) {
        case "1":
          store.setActiveView("map");
          break;
        case "2":
          store.setActiveView("tools");
          break;
        case "3":
          store.setActiveView("database");
          break;
        case "4":
          store.setActiveView("converter");
          break;
        case "5":
          store.setActiveView("settings");
          break;
        case "v":
          if (store.activeView === "map") {
            store.setViewportMode(store.viewportMode === "2d" ? "3d" : "2d");
          }
          break;
        case "t":
          if (store.activeView === "map") {
            store.setTableOpen(!store.tableOpen);
          }
          break;
        case "f":
          if (store.activeView === "map") {
            store.requestZoom({ type: "fitAll" });
          }
          break;
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const reducedMotion = prefersReducedMotion(settings.animations);
  const toastTheme = resolveEffectiveTheme(settings.theme);

  return (
    <MotionConfig reducedMotion={reducedMotion ? "always" : "user"}>
      <TooltipProvider delayDuration={250}>
        <div className="flex h-full w-full flex-col overflow-hidden bg-background text-foreground">
          <AppHeader />

          {error && (
            <div
              role="alert"
              className="flex shrink-0 items-start gap-2 border-b border-destructive/40 bg-destructive-bg px-4 py-1.5 font-sans text-xs text-destructive"
            >
              <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
              <button
                type="button"
                onClick={() => setExpandedForError((prev) => (prev === error ? null : error))}
                aria-expanded={errorExpanded}
                title={errorExpanded ? "Click to collapse error details" : "Click to expand error details"}
                className="flex flex-1 min-w-0 items-start gap-1.5 text-left cursor-pointer"
              >
                <span className={errorExpanded ? "flex-1 whitespace-pre-wrap break-words" : "flex-1 truncate"}>
                  {error}
                </span>
                {errorExpanded ? (
                  <ChevronUp className="mt-0.5 h-3.5 w-3.5 shrink-0 opacity-75" />
                ) : (
                  <ChevronDown className="mt-0.5 h-3.5 w-3.5 shrink-0 opacity-75" />
                )}
              </button>
              <button
                type="button"
                onClick={dismissError}
                aria-label="Dismiss error"
                className="rounded p-0.5 hover:bg-destructive/20 cursor-pointer"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>
          )}

          <main className="relative flex min-h-0 flex-1 overflow-hidden">
            <ErrorBoundary>
              <AnimatePresence mode="wait" initial={false}>
                <motion.div
                  key={activeView}
                  initial={reducedMotion ? false : { opacity: 0, y: 4 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={reducedMotion ? undefined : { opacity: 0, y: -4 }}
                  transition={{ duration: 0.14, ease: [0.16, 1, 0.3, 1] }}
                  className="flex h-full w-full flex-1 overflow-hidden"
                >
                  {activeView === "map" && <MapStudioView />}
                  {activeView === "tools" && <CalculationWorkspace />}
                  {activeView === "database" && <DatabaseStudio />}
                  {activeView === "converter" && <FormatConverterView />}
                  {activeView === "settings" && <SettingsPage />}
                </motion.div>
              </AnimatePresence>
            </ErrorBoundary>
          </main>

          <ImportDialog />
          <CommandPalette />
          <Toaster
            position="top-right"
            offset={{ top: 56, right: 12 }}
            theme={toastTheme}
            richColors
            closeButton
          />
        </div>
      </TooltipProvider>
    </MotionConfig>
  );
}

export default App;
