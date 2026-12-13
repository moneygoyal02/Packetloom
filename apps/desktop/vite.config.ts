import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

import packageManifest from "./package.json" with { type: "json" };

export default defineConfig({
  plugins: [react(), tailwindcss()],
  define: {
    __APP_VERSION__: JSON.stringify(packageManifest.version),
  },
  clearScreen: false,
  server: {
    // The development server listens on the loopback interface only, and only while developing.
    // A built application serves its files from inside the program and opens no port.
    host: "127.0.0.1",
    port: 1420,
    strictPort: true,
  },
  build: {
    target: ["es2022", "chrome105", "safari15"],
    outDir: "dist",
    emptyOutDir: true,
    sourcemap: false,
  },
  test: {
    // Logic tests need no document and run in plain Node. Component tests run in a simulated
    // document. Keeping them apart means a logic test cannot come to depend on a browser API.
    projects: [
      {
        extends: true,
        test: {
          name: "logic",
          environment: "node",
          include: ["src/**/*.test.ts"],
        },
      },
      {
        extends: true,
        test: {
          name: "components",
          environment: "jsdom",
          include: ["src/**/*.test.tsx"],
          setupFiles: ["./src/test/setup.ts"],
          css: false,
          // The first test of a file loads everything it stands on and renders the whole
          // window in a simulated document: four seconds on a machine that is in use, measured
          // in step 6 of Phase 5B, and more on a shared runner. The watchdog leaves room for
          // that; what a test waits for has its own, shorter limits.
          testTimeout: 20_000,
        },
      },
    ],
  },
});
