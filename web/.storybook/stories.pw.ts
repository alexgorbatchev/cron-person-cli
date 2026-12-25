import { resolve } from "node:path";
import { createCoverageMap } from "istanbul-lib-coverage";
import { CoverageReport } from "monocart-coverage-reports";
import { expect, test } from "@playwright/test";
import { runStories } from "@alexgorbatchev/storybook-test-runner-bun";

test("Storybook play tests", async ({ baseURL }) => {
  if (!baseURL) throw new Error("Storybook URL is missing");
  const results = await runStories({
    url: baseURL,
    includeTags: ["test"],
    isolation: "component",
    timeout: 60_000,
    coverageDirectory: "../.state/frontend-story-coverage",
    coverageFilter: "**/components/*.tsx",
  });
  expect(results.length).toBeGreaterThan(0);
  for (const result of results) {
    expect.soft(result.error, `${result.story.title}: ${result.story.name}`).toBeUndefined();
  }
  // The unit report includes every production file, including untouched components.
  const units = createCoverageMap(await Bun.file("../.state/frontend-unit-coverage/coverage-final.json").json());
  const stories = createCoverageMap(await Bun.file("../.state/frontend-story-coverage/coverage-final.json").json());
  // Component maps come from Chromium; API/schedule maps come from unit tests.
  // Keep zero-hit unit entries for any component the browser never loads.
  const coverage = createCoverageMap({
    ...units.toJSON(),
    ...Object.fromEntries(
      stories.files().map((path) => [resolve(path), { ...stories.fileCoverageFor(path).data, path: resolve(path) }]),
    ),
  });
  const report = new CoverageReport({
    outputDir: "../.state/frontend-coverage",
    reports: ["text", "json-summary", "lcovonly", "html"],
    cleanCache: true,
  });
  try {
    await report.add(coverage.toJSON());
    await report.generate();
  } finally {
    report.cleanCache();
  }
  const summary = coverage.getCoverageSummary();
  expect(summary.lines.pct, "Frontend line coverage").toBeGreaterThanOrEqual(90);
  expect(summary.functions.pct, "Frontend function coverage").toBeGreaterThanOrEqual(90);
});
