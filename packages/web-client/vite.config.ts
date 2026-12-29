import { defineConfig } from "vite";
import solidPlugin from "vite-plugin-solid";

export default defineConfig({
  plugins: [solidPlugin()],
  server: {
    port: 5173,
    headers: {
      "Cross-Origin-Opener-Policy": "same-origin",
      "Cross-Origin-Embedder-Policy": "require-corp",
    },
  },
  preview: {
    port: 5173,
    allowedHosts: [".trycloudflare.com"],
  },
  build: {
    target: "esnext",
  },
  optimizeDeps: {
    exclude: ["./src/wasm/sim_wasm.js"],
  },
});
