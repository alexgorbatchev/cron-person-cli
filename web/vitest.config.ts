import { defineConfig } from "vitest/config";
import { storybookTest } from "@storybook/addon-vitest/vitest-plugin";
import { playwright } from "@vitest/browser-playwright";
export default defineConfig({
  test: {
    projects: [
      { test: { name: "unit", include: ["__tests__/**/*.test.ts"] } },
      {
        plugins: [storybookTest({ configDir: "./.storybook" })],
        test: {
          name: "storybook",
          browser: { enabled: true, headless: true, provider: playwright(), instances: [{ browser: "chromium" }] },
        },
      },
    ],
    coverage: {
      provider: "v8",
      include: ["schedules.ts", "api.ts", "components/*.tsx"],
      reportsDirectory: "../.state/frontend-coverage",
      reporter: ["text", "json-summary"],
      thresholds: { lines: 90, functions: 90 },
    },
  },
});
