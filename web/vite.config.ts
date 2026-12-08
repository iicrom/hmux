import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

/**
 * Hmux web console dev/build configuration.
 *
 * The Rust `hmux serve` daemon binds to 127.0.0.1:4321 by default (or 0.0.0.0:4321
 * with `--lan`) and serves built assets from `web/dist`. During development Vite
 * proxies both the REST API and the `/ws` data plane so the browser talks to a
 * single origin (required for the relative WebSocket URL). Pass `--host` or set
 * `HMUX_DEV_HOST=0.0.0.0` to test the Vite dev server over LAN.
 */
const apiTarget = process.env.HMUX_API_TARGET || "http://127.0.0.1:4321";
const wsTarget = apiTarget.replace(/^http/i, "ws");

export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: {
    host: process.env.HMUX_DEV_HOST || "127.0.0.1",
    port: 5173,
    proxy: {
      "/api": {
        target: apiTarget,
        changeOrigin: false,
      },
      "/ws": {
        target: wsTarget,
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
          if (/[\\/]node_modules[\\/]katex[\\/]/.test(id)) {
            return "katex";
          }
          if (
            /[\\/]node_modules[\\/](react-markdown|remark-[^\\/]+|rehype-[^\\/]+|unified|mdast-[^\\/]+|micromark[^\\/]*|hast-[^\\/]+|unist-[^\\/]+|vfile[^\\/]*)[\\/]/.test(
              id
            )
          ) {
            return "markdown";
          }
          if (/[\\/]node_modules[\\/]highlight\.js[\\/]/.test(id)) {
            return "highlight";
          }
          return undefined;
        },
      },
    },
  },
});
