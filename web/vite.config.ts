import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

/**
 * Hmux web console dev/build configuration.
 *
 * The Rust `agent-hub serve` daemon binds to 127.0.0.1:4321 and serves the built
 * assets from `web/dist`. During development Vite proxies both the REST API and
 * the `/ws` data plane to that daemon, so the browser always talks to a single
 * origin (required for the relative WebSocket URL).
 */
export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: {
    host: "127.0.0.1",
    port: 5173,
    proxy: {
      "/api": {
        target: "http://127.0.0.1:4321",
        changeOrigin: false,
      },
      "/ws": {
        target: "ws://127.0.0.1:4321",
        ws: true,
        changeOrigin: false,
      },
    },
  },
  build: {
    outDir: "dist",
    sourcemap: false,
    target: "es2022",
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (!id.includes("node_modules")) return undefined;
          if (/[\\/]node_modules[\\/](react|react-dom|scheduler)[\\/]/.test(id)) {
            return "react-vendor";
          }
          if (
            /[\\/]node_modules[\\/](react-markdown|remark-[^\\/]+|unified|mdast-[^\\/]+|micromark[^\\/]*|hast-[^\\/]+|unist-[^\\/]+|vfile[^\\/]*)[\\/]/.test(
              id
            )
          ) {
            return "markdown";
          }
          return undefined;
        },
      },
    },
  },
});
