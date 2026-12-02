import { defineConfig } from "vitest/config";
export default defineConfig({
  test: {
    include: ["__tests__/**/*.test.ts"],
    coverage: {
      provider: "v8",
      include: ["schedules.ts", "api.ts", "components/*.tsx"],
      reportsDirectory: "../.state/frontend-unit-coverage",
      reporter: ["json"],
    },
  },
});
