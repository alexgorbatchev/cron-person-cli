import { isDeepStrictEqual } from "node:util";

// rust-anything's app comparator has no known-difference support. Keep its raw
// report intact and accept only the exact, approved case/argument/field deltas.
const child = Bun.spawn(["rust-anything", "app", "replay", ".", ...process.argv.slice(2), "--json"], {
  stdout: "pipe", stderr: "inherit",
});
const report = await new Response(child.stdout).json();
const code = await child.exited;
const known = await Bun.file(new URL("./cli-known-diffs.json", import.meta.url)).json();
const remaining = new Map(known.map(({ reason, ...difference }) => [difference.case, difference]));
if (remaining.size !== known.length) throw new Error("duplicate approved case");
const unexpected = [];
for (const failure of report.failures) {
  if (isDeepStrictEqual(failure, remaining.get(failure.case))) remaining.delete(failure.case);
  else unexpected.push(failure);
}
const accepted = report.failures.length - unexpected.length;
const success = [0, 1].includes(code) && report.skipped === 0
  && unexpected.length === 0 && remaining.size === 0
  && report.passed + accepted === report.total;
console.log(JSON.stringify({
  success, originalComparatorExitCode: code,
  exact: report.passed, accepted, total: report.total,
  unexpected, staleApprovals: [...remaining.keys()],
  fallback: {cases: report.fallback.cases, total: report.fallback.total, rate: report.fallback.rate},
  originalComparatorReport: report,
}, null, 2));
process.exitCode = success ? 0 : 1;
