import { defineConfig } from "vitest/config";
import preact from "@preact/preset-vite";

// The built interface is served by the app's own server (never by Vite at run time), and its
// Content-Security-Policy allows only same-origin files, so nothing may be inlined as data: URIs.
export default defineConfig({
  plugins: [preact()],
  build: {
    outDir: "dist",
    emptyOutDir: true,
    assetsInlineLimit: 0,
    sourcemap: false,
    target: "es2022",
  },
  test: {
    environment: "node",
    include: ["src/**/*.test.{ts,tsx}"],
  },
});
