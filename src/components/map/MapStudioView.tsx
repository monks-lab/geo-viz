import * as React from "react";
import { LayerSidebar } from "./LayerSidebar";
import { LeafletCanvas } from "./LeafletCanvas";
import { AttributeTableDrawer } from "@/components/table/AttributeTableDrawer";
import { useGeoStore } from "@/store/useGeoStore";

// Strictly code-split Three.js into its own lazy-loaded chunk!
const ThreeViewport = React.lazy(() => import("./ThreeViewport"));

export function MapStudioView() {
  const viewportMode = useGeoStore((s) => s.viewportMode);

  return (
    <section
      aria-label="Map Studio workspace"
      className="flex h-full w-full flex-1 overflow-hidden bg-background"
    >
      <LayerSidebar />

      <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
        <div className="relative flex min-h-0 flex-1 overflow-hidden">
          {viewportMode === "3d" ? (
            <React.Suspense
              fallback={
                <div className="flex h-full w-full items-center justify-center bg-background font-mono text-xs text-muted-foreground">
                  Loading 3D viewport...
                </div>
              }
            >
              <ThreeViewport />
            </React.Suspense>
          ) : (
            <LeafletCanvas />
          )}
        </div>

        <AttributeTableDrawer />
      </div>
    </section>
  );
}
