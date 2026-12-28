import { resolve } from "node:path";
import { createCoverageMap, type FileCoverageData } from "istanbul-lib-coverage";
import { CoverageReport } from "monocart-coverage-reports";
import { expect, test } from "@playwright/test";
import { runStories } from "@alexgorbatchev/storybook-test-runner-bun";

function emptyFileCoverage(path: string): FileCoverageData {
  const loc = { start: { line: 1, column: 0 }, end: { line: 1, column: 1 } };
  return {
    path,
    statementMap: { "0": loc },
    fnMap: { "0": { name: "(unloaded)", decl: loc, loc, line: 1 } },
    branchMap: {},
    s: { "0": 0 },
    f: { "0": 0 },
    b: {},
  };
}

type LcovLineHit = [number, number];

function parseLcov(content: string): Record<string, FileCoverageData> {
  const files: Record<string, FileCoverageData> = {};
  for (const record of content.split("end_of_record")) {
    let sourceFile = "";
    let fnFound = 0;
    let fnHit = 0;
    const lines: LcovLineHit[] = [];
    for (const rawLine of record.split("\n")) {
      const line = rawLine.trim();
      if (line.startsWith("SF:")) sourceFile = resolve(line.slice(3));
      else if (line.startsWith("FNF:")) fnFound = Number(line.slice(4));
      else if (line.startsWith("FNH:")) fnHit = Number(line.slice(4));
      else if (line.startsWith("DA:")) {
        const [lineNo, hits] = line.slice(3).split(",");
        if (lineNo !== undefined && hits !== undefined) lines.push([Number(lineNo), Number(hits)]);
      }
    }
    if (!sourceFile) continue;
    const statementMap: FileCoverageData["statementMap"] = {};
    const s: FileCoverageData["s"] = {};
    for (const [index, [lineNo, hits]] of lines.entries()) {
      const id = String(index);
      statementMap[id] = { start: { line: lineNo, column: 0 }, end: { line: lineNo, column: 1 } };
      s[id] = hits;
    }
    const fnMap: FileCoverageData["fnMap"] = {};
    const f: FileCoverageData["f"] = {};
    for (let index = 0; index < fnFound; index++) {
      const id = String(index);
      const loc = { start: { line: 1, column: 0 }, end: { line: 1, column: 1 } };
      fnMap[id] = { name: `fn_${id}`, decl: loc, loc, line: 1 };
      f[id] = index < fnHit ? 1 : 0;
    }
    files[sourceFile] = { path: sourceFile, statementMap, fnMap, branchMap: {}, s, f, b: {} };
  }
  return files;
}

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
  const units = parseLcov(await Bun.file("../.state/frontend-unit-coverage/lcov.info").text());
  const stories = createCoverageMap(await Bun.file("../.state/frontend-story-coverage/coverage-final.json").json());
  const storyFiles = Object.fromEntries(
    stories.files().map((path) => [resolve(path), { ...stories.fileCoverageFor(path).data, path: resolve(path) }]),
  );
  // Keep zero-hit entries for any production component the browser never loads.
  const unloadedComponents: Record<string, FileCoverageData> = {};
  for (const relPath of new Bun.Glob("components/*.tsx").scanSync(".")) {
    const absPath = resolve(relPath);
    if (!(absPath in storyFiles)) unloadedComponents[absPath] = emptyFileCoverage(absPath);
  }
  const coverage = createCoverageMap({ ...unloadedComponents, ...units, ...storyFiles });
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
