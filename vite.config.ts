import path from "node:path";
import process from "node:process";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      "@": path.resolve(import.meta.dirname, "./src"),
    },
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
  build: {
    outDir: "dist",
    target: "es2022",
    sourcemap: false,
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.includes("node_modules/three/")) {
            return "three-vendor";
          }
          if (id.includes("node_modules/leaflet/")) {
            return "leaflet-vendor";
          }
          if (id.includes("node_modules/gsap/") || id.includes("node_modules/@gsap/")) {
            return "gsap-vendor";
          }
          if (id.includes("node_modules/motion/") || id.includes("node_modules/framer-motion/")) {
            return "motion-vendor";
          }
          if (id.includes("node_modules/@radix-ui/") || id.includes("node_modules/cmdk/")) {
            return "radix-vendor";
          }
          if (id.includes("node_modules/react/") || id.includes("node_modules/react-dom/")) {
            return "react-vendor";
          }
          return undefined;
        },
      },
    },
  },
});
