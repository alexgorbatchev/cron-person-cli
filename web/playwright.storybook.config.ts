import { defineConfig } from "@playwright/test";

// Inherit the allocated port in Playwright's workers; concurrent checkouts get separate servers.
if (!process.env.STORYBOOK_TEST_PORT) {
  const reservation = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: () => new Response() });
  process.env.STORYBOOK_TEST_PORT = String(reservation.port);
  reservation.stop(true);
}
const url = `http://127.0.0.1:${process.env.STORYBOOK_TEST_PORT}`;

export default defineConfig({
  testDir: ".storybook",
  testMatch: "*.pw.ts",
  workers: 1,
  retries: 0,
  timeout: 600_000,
  reporter: "list",
  outputDir: "../.state/frontend-story-results",
  use: { baseURL: url },
  webServer: {
    command: `bun run storybook dev --ci --no-open --host 127.0.0.1 --port ${process.env.STORYBOOK_TEST_PORT} --exact-port`,
    url: `${url}/index.json`,
    reuseExistingServer: false,
    timeout: 120_000,
    gracefulShutdown: { signal: "SIGTERM", timeout: 10_000 },
  },
});
