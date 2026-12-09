import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vitest/config";
import { monacoSanitizerPlugin } from "./vite.monacoSanitizer";

export default defineConfig({
  plugins: [monacoSanitizerPlugin(), vue()],
  test: {
    environment: "jsdom",
    include: ["src/**/*.spec.ts"],
  },
});
