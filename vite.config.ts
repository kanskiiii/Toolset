import { fileURLToPath } from "node:url";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

const runtime = fileURLToPath(new URL("./src/jsx-runtime.ts", import.meta.url));

export default defineConfig({
  // Our own jsx-runtime.ts puts texts into the chosen language.
  plugins: [react({ jsxImportSource: "said" }), tailwindcss()],
  resolve: { alias: { "said/jsx-runtime": runtime, "said/jsx-dev-runtime": runtime } },
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
  // The second page is what a cooler's screen shows.
  build: { chunkSizeWarningLimit: 1200, rollupOptions: { input: ["index.html", "screen.html"] } },
});
