import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import { monacoSanitizerPlugin } from "./vite.monacoSanitizer";

export default defineConfig({
  plugins: [monacoSanitizerPlugin(), vue()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    fs: { allow: [".."] },
  },
});
