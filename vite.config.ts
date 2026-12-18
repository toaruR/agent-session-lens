import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// Large ignored dirs (target/, .cache/, .strict-goal/) stall the dev server on Windows
// and leave the Tauri dev window blank, so keep them out of the watcher and dep scan.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    watch: { ignored: ["**/target/**", "**/.cache/**", "**/.strict-goal/**", "**/src-tauri/**", "**/crates/**"] },
  },
  optimizeDeps: { entries: ["index.html"] },
  build: { target: "es2022", outDir: "dist" },
});
