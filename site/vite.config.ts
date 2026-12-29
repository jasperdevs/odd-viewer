import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { base } from "./scripts/base.mjs";

export default defineConfig({
  plugins: [react()],
  base,
  build: {
    outDir: "dist",
    rollupOptions: {
      output: {
        manualChunks: (id) => (/node_modules.*react/.test(id) ? "react" : undefined),
      },
    },
  },
});
