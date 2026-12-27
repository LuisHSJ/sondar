import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

// O app embute a pasta dist inteira e a serve por um endereço interno.
export default defineConfig({
  plugins: [react()],
  base: "./",
  build: { modulePreload: { polyfill: false } },
  server: { port: 5179, strictPort: true },
  test: { environment: "jsdom", include: ["src/**/*.test.{ts,tsx}"] },
});
