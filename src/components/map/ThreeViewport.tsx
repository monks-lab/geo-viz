import * as React from "react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import gsap from "gsap";
import { useGSAP } from "@gsap/react";
import {
  AlertTriangle,
  Box,
  Compass,
  Grid3x3,
  Layers,
  Map as MapIcon,
  Mountain,
  RotateCcw,
} from "lucide-react";
import { api } from "@/api/client";
import type { ColorRamp, ExtrusionMeshData, TerrainMeshData } from "@/api/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeSelect } from "@/components/ui/input";
import { Slider } from "@/components/ui/primitives";
import { COLOR_RAMPS } from "@/lib/colorRamps";
import { prefersReducedMotion, resolveEffectiveTheme } from "@/lib/utils";
import { useGeoStore } from "@/store/useGeoStore";

gsap.registerPlugin(useGSAP);

type SceneSourceMode = "terrain" | "extrusion";

function checkWebGLSupport(): boolean {
  try {
    const canvas = document.createElement("canvas");
    return Boolean(
      window.WebGLRenderingContext &&
        (canvas.getContext("webgl2") || canvas.getContext("webgl")),
    );
  } catch {
    return false;
  }
}

export default function ThreeViewport() {
  const layers = useGeoStore((s) => s.layers);
  const datasets = useGeoStore((s) => s.datasets);
  const rasters = useGeoStore((s) => s.rasters);
  const activeLayerId = useGeoStore((s) => s.activeLayerId);
  const settings = useGeoStore((s) => s.settings);
  const setViewportMode = useGeoStore((s) => s.setViewportMode);
  const setActiveFeature = useGeoStore((s) => s.setActiveFeature);
  const setTableOpen = useGeoStore((s) => s.setTableOpen);
  const loadSampleDataset = useGeoStore((s) => s.loadSampleDataset);

  const [webglOk] = React.useState(() => checkWebGLSupport());
  const [sourceMode, setSourceMode] = React.useState<SceneSourceMode>(() =>
    rasters.length > 0 ? "terrain" : "extrusion",
  );
  const [selectedRasterId, setSelectedRasterId] = React.useState<string>(rasters[0]?.id ?? "");
  const [selectedDatasetId, setSelectedDatasetId] = React.useState<string>(() => {
    const active = layers.find((l) => l.id === activeLayerId);
    return active?.dataset_id ?? datasets[0]?.id ?? "";
  });
  const [heightField, setHeightField] = React.useState<string>("");
  const [colorRamp, setColorRamp] = React.useState<ColorRamp>(settings.default_color_ramp);
  const [exaggeration, setExaggeration] = React.useState<number>(settings.three_exaggeration);
  const [exaggerationDraft, setExaggerationDraft] = React.useState<number>(
    settings.three_exaggeration,
  );
  const [wireframe, setWireframe] = React.useState<boolean>(settings.three_wireframe);
  const [loading, setLoading] = React.useState(false);
  const [error, setError] = React.useState<string | null>(null);
  const [meshSummary, setMeshSummary] = React.useState<string>("");
  const [pickedInfo, setPickedInfo] = React.useState<{
    featureIndex: number;
    label?: string | null;
    value?: number | null;
  } | null>(null);

  const mountRef = React.useRef<HTMLDivElement>(null);
  const sceneRef = React.useRef<THREE.Scene | null>(null);
  const cameraRef = React.useRef<THREE.PerspectiveCamera | null>(null);
  const controlsRef = React.useRef<OrbitControls | null>(null);
  const activeMeshRef = React.useRef<THREE.Mesh | null>(null);
  const extrusionDataRef = React.useRef<ExtrusionMeshData | null>(null);

  const { contextSafe } = useGSAP({ scope: mountRef });

  const effectiveRasterId = selectedRasterId || rasters[0]?.id || "";
  const effectiveDatasetId = selectedDatasetId || datasets[0]?.id || "";

  const currentDataset = React.useMemo(
    () => datasets.find((d) => d.id === effectiveDatasetId) ?? null,
    [datasets, effectiveDatasetId],
  );

  const numericFields = React.useMemo(
    () =>
      (currentDataset?.properties_schema ?? [])
        .filter((f) => f.field_type === "number" || f.field_type === "integer")
        .map((f) => f.name),
    [currentDataset],
  );

  const effectiveHeightField =
    heightField === "__uniform__"
      ? ""
      : numericFields.includes(heightField)
        ? heightField
        : (numericFields[0] ?? "");

  // Smooth GSAP camera choreography
  const flyCamera = React.useCallback(
    (x: number, y: number, z: number) => {
      const run = contextSafe(() => {
        const cam = cameraRef.current;
        const ctrl = controlsRef.current;
        if (!cam || !ctrl) return;
        const dur = prefersReducedMotion(settings.animations) ? 0 : 0.75;
        gsap.to(cam.position, {
          x,
          y,
          z,
          duration: dur,
          ease: "power3.out",
          onUpdate: () => ctrl.update(),
        });
        gsap.to(ctrl.target, {
          x: 0,
          y: 0,
          z: 0,
          duration: dur,
          ease: "power3.out",
          onUpdate: () => ctrl.update(),
        });
      });
      run();
    },
    [contextSafe, settings.animations],
  );

  // Boot Three.js WebGL scene with deterministic cleanup
  React.useEffect(() => {
    if (!webglOk) return;
    const container = mountRef.current;
    if (!container) return;

    const scene = new THREE.Scene();
    const isLight = resolveEffectiveTheme(settings.theme) === "light";
    scene.background = new THREE.Color(isLight ? "#eae8e1" : "#070708");
    scene.fog = new THREE.FogExp2(isLight ? "#eae8e1" : "#070708", 0.0022);

    const width = Math.max(1, container.clientWidth);
    const height = Math.max(1, container.clientHeight);
    const camera = new THREE.PerspectiveCamera(45, width / height, 0.1, 2000);
    camera.position.set(120, 95, 130);

    const renderer = new THREE.WebGLRenderer({
      antialias: settings.three_antialias,
      powerPreference: "high-performance",
    });
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, settings.three_max_pixel_ratio));
    renderer.setSize(width, height);
    container.appendChild(renderer.domElement);

    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;
    controls.dampingFactor = 0.06;
    controls.maxPolarAngle = Math.PI / 2 - 0.04;

    // Studio Lighting + Ground Reference Grid
    scene.add(new THREE.AmbientLight(0xffffff, isLight ? 0.85 : 0.65));
    const keyLight = new THREE.DirectionalLight(0xffffff, 1.5);
    keyLight.position.set(120, 180, 90);
    scene.add(keyLight);
    const fillLight = new THREE.DirectionalLight(0x38bdf8, 0.45);
    fillLight.position.set(-100, 60, -90);
    scene.add(fillLight);

    const gridHelper = new THREE.GridHelper(
      240,
      24,
      isLight ? 0xd5d2c8 : 0x27272a,
      isLight ? 0xe5e3dc : 0x1c1c20,
    );
    gridHelper.position.y = -0.2;
    scene.add(gridHelper);

    sceneRef.current = scene;
    cameraRef.current = camera;
    controlsRef.current = controls;

    // Raycaster for extruded feature click-to-inspect
    const raycaster = new THREE.Raycaster();
    const pointer = new THREE.Vector2();
    const onPointerClick = (ev: MouseEvent) => {
      const mesh = activeMeshRef.current;
      const extData = extrusionDataRef.current;
      if (!mesh || !extData || extData.feature_picks.length === 0) return;
      const rect = renderer.domElement.getBoundingClientRect();
      pointer.x = ((ev.clientX - rect.left) / rect.width) * 2 - 1;
      pointer.y = -((ev.clientY - rect.top) / rect.height) * 2 + 1;
      raycaster.setFromCamera(pointer, camera);
      const hits = raycaster.intersectObject(mesh, false);
      if (hits.length > 0 && hits[0].faceIndex !== undefined && hits[0].faceIndex !== null) {
        const tri = hits[0].faceIndex;
        const pick = extData.feature_picks.find(
          (p) => tri >= p.start_triangle && tri < p.start_triangle + p.triangle_count,
        );
        if (pick) {
          setPickedInfo({
            featureIndex: pick.feature_index,
            label: pick.label,
            value: pick.value,
          });
          setActiveFeature(pick.feature_index);
        }
      }
    };
    renderer.domElement.addEventListener("click", onPointerClick);

    let rafId = 0;
    const animate = () => {
      rafId = requestAnimationFrame(animate);
      controls.update();
      renderer.render(scene, camera);
    };
    animate();

    const resizeObserver = new ResizeObserver(() => {
      const w = Math.max(1, container.clientWidth);
      const h = Math.max(1, container.clientHeight);
      camera.aspect = w / h;
      camera.updateProjectionMatrix();
      renderer.setSize(w, h);
    });
    resizeObserver.observe(container);

    return () => {
      cancelAnimationFrame(rafId);
      resizeObserver.disconnect();
      renderer.domElement.removeEventListener("click", onPointerClick);
      gsap.killTweensOf(camera.position);
      gsap.killTweensOf(controls.target);
      if (activeMeshRef.current) {
        gsap.killTweensOf(activeMeshRef.current.scale);
      }
      controls.dispose();
      scene.traverse((obj) => {
        if (
          obj instanceof THREE.Mesh ||
          obj instanceof THREE.Line ||
          obj instanceof THREE.LineSegments
        ) {
          obj.geometry?.dispose();
          if (Array.isArray(obj.material)) {
            obj.material.forEach((mat) => mat.dispose());
          } else {
            obj.material?.dispose();
          }
        }
      });
      renderer.dispose();
      if (container.contains(renderer.domElement)) {
        container.removeChild(renderer.domElement);
      }
      sceneRef.current = null;
      cameraRef.current = null;
      controlsRef.current = null;
      activeMeshRef.current = null;
    };
  }, [webglOk, settings.theme, settings.three_antialias, settings.three_max_pixel_ratio, setActiveFeature]);

  // Helper to replace active geometry in scene safely
  const mountGeometry = React.useCallback(
    (positions: number[], normals: number[], colors: number[], indices: number[]) => {
      const scene = sceneRef.current;
      if (!scene) return;

      if (activeMeshRef.current) {
        gsap.killTweensOf(activeMeshRef.current.scale);
        scene.remove(activeMeshRef.current);
        activeMeshRef.current.geometry.dispose();
        (activeMeshRef.current.material as THREE.Material).dispose();
        activeMeshRef.current = null;
      }

      if (positions.length === 0 || indices.length === 0) return;

      // Uniformly scale X, Y, Z into ~120 scene units so Rust's exact vertical_exaggeration
      // and surface normals remain mathematically faithful without clamping or skewing!
      let minX = Infinity,
        maxX = -Infinity,
        minY = Infinity,
        maxY = -Infinity,
        minZ = Infinity,
        maxZ = -Infinity;
      for (let i = 0; i < positions.length; i += 3) {
        const x = positions[i];
        const y = positions[i + 1];
        const z = positions[i + 2];
        if (x < minX) minX = x;
        if (x > maxX) maxX = x;
        if (y < minY) minY = y;
        if (y > maxY) maxY = y;
        if (z < minZ) minZ = z;
        if (z > maxZ) maxZ = z;
      }
      const spanXZ = Math.max(1e-6, maxX - minX, maxZ - minZ);
      const uniformScale = 120 / spanXZ;
      const cx = (minX + maxX) / 2;
      const cz = (minZ + maxZ) / 2;

      const normPos = new Float32Array(positions.length);
      for (let i = 0; i < positions.length; i += 3) {
        normPos[i] = (positions[i] - cx) * uniformScale;
        normPos[i + 1] = (positions[i + 1] - minY) * uniformScale;
        normPos[i + 2] = (positions[i + 2] - cz) * uniformScale;
      }

      const geometry = new THREE.BufferGeometry();
      geometry.setAttribute("position", new THREE.BufferAttribute(normPos, 3));
      if (normals.length === positions.length) {
        geometry.setAttribute("normal", new THREE.BufferAttribute(new Float32Array(normals), 3));
      } else {
        geometry.computeVertexNormals();
      }
      if (colors.length === positions.length) {
        geometry.setAttribute("color", new THREE.BufferAttribute(new Float32Array(colors), 3));
      }
      geometry.setIndex(indices);
      geometry.computeBoundingSphere();

      const material = new THREE.MeshStandardMaterial({
        vertexColors: colors.length === positions.length,
        color: colors.length === positions.length ? 0xffffff : 0x38bdf8,
        roughness: 0.62,
        metalness: 0.12,
        side: THREE.DoubleSide,
        wireframe,
      });

      const mesh = new THREE.Mesh(geometry, material);
      scene.add(mesh);
      activeMeshRef.current = mesh;

      // Crisp GSAP elevation reveal (scoped via contextSafe, honors reduced motion)
      if (!prefersReducedMotion(settings.animations)) {
        mesh.scale.y = 0.01;
        const animateReveal = contextSafe(() => {
          gsap.to(mesh.scale, {
            y: 1,
            duration: 0.65,
            ease: "power3.out",
          });
        });
        animateReveal();
      }
    },
    [wireframe, settings.animations, contextSafe],
  );

  // Sync wireframe toggle live without refetching mesh
  React.useEffect(() => {
    const mesh = activeMeshRef.current;
    if (mesh && mesh.material instanceof THREE.MeshStandardMaterial) {
      mesh.material.wireframe = wireframe;
    }
  }, [wireframe]);

  // Fetch Rust 3D Terrain or Extrusion Mesh
  React.useEffect(() => {
    if (!webglOk) return;
    let cancelled = false;

    const loadMesh = async () => {
      setError(null);
      setPickedInfo(null);
      extrusionDataRef.current = null;

      if (sourceMode === "terrain") {
        if (!effectiveRasterId) {
          setMeshSummary("");
          return;
        }
        setLoading(true);
        try {
          const data: TerrainMeshData = await api.generateTerrainMesh(
            effectiveRasterId,
            128,
            exaggeration,
          );
          if (cancelled) return;
          mountGeometry(data.positions, data.normals, data.colors, data.indices);
          setMeshSummary(
            `${data.width}×${data.height} DEM · ${data.min_elevation.toFixed(0)}m – ${data.max_elevation.toFixed(0)}m`,
          );
        } catch (err) {
          if (!cancelled) setError(err instanceof Error ? err.message : String(err));
        } finally {
          if (!cancelled) setLoading(false);
        }
      } else {
        if (!effectiveDatasetId) {
          setMeshSummary("");
          return;
        }
        setLoading(true);
        try {
          const data: ExtrusionMeshData = await api.generateExtrusionMesh({
            dataset_id: effectiveDatasetId,
            height_field: effectiveHeightField || null,
            height_scale: exaggeration,
            color_field: effectiveHeightField || null,
            ramp: colorRamp,
          });
          if (cancelled) return;
          extrusionDataRef.current = data;
          mountGeometry(data.positions, data.normals, data.colors, data.indices);
          setMeshSummary(
            `${data.feature_count.toLocaleString()} extruded features · ${data.min_value.toFixed(1)} – ${data.max_value.toFixed(1)}`,
          );
        } catch (err) {
          if (!cancelled) setError(err instanceof Error ? err.message : String(err));
        } finally {
          if (!cancelled) setLoading(false);
        }
      }
    };

    void loadMesh();
    return () => {
      cancelled = true;
    };
  }, [
    webglOk,
    sourceMode,
    effectiveRasterId,
    effectiveDatasetId,
    effectiveHeightField,
    colorRamp,
    exaggeration,
    mountGeometry,
  ]);

  if (!webglOk) {
    return (
      <div className="flex h-full flex-1 flex-col items-center justify-center gap-3 bg-background p-6 text-center">
        <AlertTriangle className="h-9 w-9 text-warning" />
        <h3 className="text-sm font-semibold text-foreground">WebGL Context Unavailable</h3>
        <p className="max-w-sm text-xs text-muted-foreground">
          Hardware 3D rendering is not available in this graphics environment. Continue in the 2D
          Cartographic Map Studio.
        </p>
        <Button onClick={() => setViewportMode("2d")}>
          <MapIcon className="h-3.5 w-3.5" />
          Return to 2D Map
        </Button>
      </div>
    );
  }

  return (
    <div className="relative h-full w-full flex-1 overflow-hidden bg-background">
      {/* Three.js WebGL Mount */}
      <div ref={mountRef} className="absolute inset-0" aria-label="Interactive 3D Geospatial Viewport" />

      {/* Top-Left 2D/3D Switch + Mode Selector */}
      <div className="absolute left-3 top-3 z-20 flex flex-wrap items-center gap-2">
        <div
          role="group"
          aria-label="Viewport mode"
          className="inline-flex items-center rounded-lg border border-border-strong bg-card/90 p-0.5 shadow-lg backdrop-blur-md"
        >
          <button
            type="button"
            aria-pressed={false}
            onClick={() => setViewportMode("2d")}
            className="rounded-md px-2.5 py-1 text-[0.6875rem] font-medium text-muted-foreground hover:text-foreground cursor-pointer"
          >
            2D Map
          </button>
          <button
            type="button"
            aria-pressed={true}
            className="rounded-md bg-primary px-2.5 py-1 text-[0.6875rem] font-semibold text-primary-foreground cursor-pointer"
          >
            3D Scene
          </button>
        </div>

        <div
          role="group"
          aria-label="3D source mode"
          className="inline-flex items-center rounded-lg border border-border-strong bg-card/90 p-0.5 shadow-lg backdrop-blur-md"
        >
          <button
            type="button"
            aria-pressed={sourceMode === "terrain"}
            onClick={() => setSourceMode("terrain")}
            className={`flex items-center gap-1 rounded-md px-2.5 py-1 text-[0.6875rem] font-medium cursor-pointer ${
              sourceMode === "terrain"
                ? "bg-surface-raised text-accent-text"
                : "text-muted-foreground hover:text-foreground"
            }`}
          >
            <Mountain className="h-3.5 w-3.5" />
            DEM Terrain
          </button>
          <button
            type="button"
            aria-pressed={sourceMode === "extrusion"}
            onClick={() => setSourceMode("extrusion")}
            className={`flex items-center gap-1 rounded-md px-2.5 py-1 text-[0.6875rem] font-medium cursor-pointer ${
              sourceMode === "extrusion"
                ? "bg-surface-raised text-accent-text"
                : "text-muted-foreground hover:text-foreground"
            }`}
          >
            <Layers className="h-3.5 w-3.5" />
            Vector Extrusion
          </button>
        </div>
      </div>

      {/* Top-Right GSAP Camera Presets */}
      <div className="absolute right-3 top-3 z-20 flex items-center gap-1 rounded-lg border border-border-strong bg-card/90 p-1 shadow-lg backdrop-blur-md">
        <Button size="xs" variant="ghost" onClick={() => flyCamera(120, 95, 130)}>
          Isometric
        </Button>
        <Button size="xs" variant="ghost" onClick={() => flyCamera(0.1, 185, 0.1)}>
          Top-Down
        </Button>
        <Button size="xs" variant="ghost" onClick={() => flyCamera(155, 42, 95)}>
          Low Oblique
        </Button>
        <Button
          size="icon-xs"
          variant="ghost"
          title="Reset camera"
          aria-label="Reset camera"
          onClick={() => flyCamera(120, 95, 130)}
        >
          <RotateCcw className="h-3.5 w-3.5" />
        </Button>
      </div>

      {/* Left Control Panel */}
      <div className="absolute left-3 top-14 z-20 w-64 space-y-2.5 rounded-xl border border-border-strong bg-card/92 p-3 shadow-2xl backdrop-blur-md text-xs">
        {sourceMode === "terrain" ? (
          rasters.length > 0 ? (
            <div className="space-y-1">
              <span className="text-[0.6875rem] font-semibold uppercase tracking-wide text-muted-foreground">
                DEM Raster Source
              </span>
              <NativeSelect
                className="h-7 text-[0.6875rem]"
                value={effectiveRasterId}
                onChange={(e) => setSelectedRasterId(e.target.value)}
              >
                {rasters.map((r) => (
                  <option key={r.id} value={r.id}>
                    {r.name} ({r.width}×{r.height})
                  </option>
                ))}
              </NativeSelect>
            </div>
          ) : (
            <div className="space-y-2 text-center py-2">
              <p className="text-[0.6875rem] text-muted-foreground">No DEM raster loaded.</p>
              <Button size="xs" onClick={() => void loadSampleDataset("alpine_dem")}>
                <Mountain className="h-3.5 w-3.5" />
                Load Alpine DEM
              </Button>
            </div>
          )
        ) : datasets.length > 0 ? (
          <>
            <div className="space-y-1">
              <span className="text-[0.6875rem] font-semibold uppercase tracking-wide text-muted-foreground">
                Vector Dataset
              </span>
              <NativeSelect
                className="h-7 text-[0.6875rem]"
                value={effectiveDatasetId}
                onChange={(e) => setSelectedDatasetId(e.target.value)}
              >
                {datasets.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.name} ({d.feature_count})
                  </option>
                ))}
              </NativeSelect>
            </div>

            <div className="space-y-1">
              <span className="text-[0.6875rem] font-semibold uppercase tracking-wide text-muted-foreground">
                Extrusion Height Attribute
              </span>
              <NativeSelect
                className="h-7 text-[0.6875rem]"
                value={effectiveHeightField || "__uniform__"}
                onChange={(e) => setHeightField(e.target.value)}
              >
                <option value="__uniform__">Uniform Height</option>
                {numericFields.map((f) => (
                  <option key={f} value={f}>
                    {f}
                  </option>
                ))}
              </NativeSelect>
            </div>

            <div className="space-y-1">
              <span className="text-[0.6875rem] font-semibold uppercase tracking-wide text-muted-foreground">
                Color Ramp
              </span>
              <NativeSelect
                className="h-7 text-[0.6875rem]"
                value={colorRamp}
                onChange={(e) => setColorRamp(e.target.value as ColorRamp)}
              >
                {COLOR_RAMPS.map((r) => (
                  <option key={r.key} value={r.key}>
                    {r.label}
                  </option>
                ))}
              </NativeSelect>
            </div>
          </>
        ) : (
          <div className="space-y-2 text-center py-2">
            <p className="text-[0.6875rem] text-muted-foreground">No vector layer loaded.</p>
            <Button size="xs" onClick={() => void loadSampleDataset("urban_districts")}>
              <Box className="h-3.5 w-3.5" />
              Load Urban Districts
            </Button>
          </div>
        )}

        {/* Vertical Exaggeration */}
        <div className="space-y-1 pt-1">
          <div className="flex justify-between text-[0.6875rem]">
            <span className="text-muted-foreground">Vertical Exaggeration</span>
            <span className="font-mono font-semibold text-accent-text">
              {exaggerationDraft.toFixed(1)}×
            </span>
          </div>
          <Slider
            ariaLabel="Vertical exaggeration"
            min={0.5}
            max={10}
            step={0.5}
            value={[exaggerationDraft]}
            onValueChange={([v]) => setExaggerationDraft(v)}
            onValueCommit={([v]) => {
              setExaggerationDraft(v);
              setExaggeration(v);
            }}
          />
        </div>

        <Button
          size="xs"
          variant={wireframe ? "accent" : "secondary"}
          className="w-full"
          onClick={() => setWireframe(!wireframe)}
        >
          <Grid3x3 className="h-3.5 w-3.5" />
          {wireframe ? "Wireframe On" : "Wireframe Off"}
        </Button>

        {loading && (
          <div className="font-mono text-[0.6875rem] text-accent-text">Building 3D mesh...</div>
        )}
        {error && (
          <div className="rounded border border-destructive/40 bg-destructive-bg p-2 font-mono text-[0.6875rem] text-destructive">
            {error}
          </div>
        )}
      </div>

      {/* Raycast Pick Inspection HUD */}
      {pickedInfo && (
        <div className="absolute bottom-10 right-3 z-20 rounded-lg border border-accent-glow/50 bg-card/95 px-3 py-2 text-xs shadow-xl backdrop-blur-md">
          <div className="flex items-center justify-between gap-4">
            <span className="font-semibold text-foreground">
              {pickedInfo.label || `Feature #${pickedInfo.featureIndex + 1}`}
            </span>
            {pickedInfo.value !== undefined && pickedInfo.value !== null && (
              <Badge variant="default" className="font-mono">
                {pickedInfo.value.toLocaleString()}
              </Badge>
            )}
          </div>
          <button
            type="button"
            onClick={() => setTableOpen(true)}
            className="mt-1 text-[0.6875rem] text-accent-text hover:underline cursor-pointer"
          >
            Inspect in Attribute Table →
          </button>
        </div>
      )}

      {/* 3D Status Footer */}
      <footer className="absolute inset-x-0 bottom-0 z-20 flex h-7 items-center justify-between border-t border-border bg-card/95 px-3 font-mono text-[0.6875rem] text-muted-foreground backdrop-blur-md">
        <span className="flex items-center gap-1.5">
          <Compass className="h-3.5 w-3.5 text-accent-text" />
          Drag orbit · Right-drag pan · Scroll zoom
        </span>
        <span className="text-foreground">{meshSummary || "Ready"}</span>
      </footer>
    </div>
  );
}
