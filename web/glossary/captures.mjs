const DASHBOARD = "web/components/Dashboard.tsx";
const TASKS = "web/components/TaskEditor.tsx";
const SCHEDULE = "web/components/ScheduleEditor.tsx";
const SCHEDULES = "web/schedules.ts";

const REPORTS = `# Reports for the shop
REPORT_FORMAT=pdf
0 9 * * 1-5 ./daily-summary.sh
*/15 * * * * ./sync-orders.sh
30 6 1 * * ./monthly-invoices.sh
`;

/**
 * The dashboard's API with made-up directories. `?state=` in a capture's path picks what it answers:
 * `untracked` has no directories, `locked` refuses to list them, `empty` holds no tasks,
 * `invalid` refuses to save and `slow` never answers a save.
 */
async function setup(page) {
  let saved = { content: REPORTS, revision: "1", status: "allowed" };
  await page.route("**/api/**", async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    const state = new URL(page.url()).searchParams.get("state");
    if (url.pathname === "/api/directories") {
      if (state === "locked") return route.fulfill({ status: 401, body: "unauthorized\n" });
      const names = state === "untracked" ? [] : ["backups", "reports", "website"];
      return route.fulfill({ json: names.map((name) => ({ dir: `/projects/${name}` })) });
    }
    if (request.method() === "GET") {
      const dir = url.searchParams.get("dir");
      if (state === "empty")
        return route.fulfill({ json: { dir, content: "", revision: "0", status: "missing_cronrc" } });
      return route.fulfill({ json: { dir, ...saved } });
    }
    if (state === "slow") return;
    if (state === "invalid") {
      return route.fulfill({
        status: 400,
        body: 'line 6: invalid cron schedule "0 25 * * *": end of range (25) above maximum (23): 25\n',
      });
    }
    const { content } = request.postDataJSON();
    if (request.method() === "PUT") saved = { content, revision: "2", status: "changed" };
    else saved = { ...saved, status: "allowed" };
    return route.fulfill({ json: { ok: true } });
  });
}

const SHORT = { width: 1051, height: 580 };

const button = (page, name) => page.getByRole("button", { name, exact: true });

async function openReports(page) {
  await button(page, "reports").click();
  await page.getByRole("heading", { name: "reports" }).waitFor();
}

async function addTask(page) {
  await openReports(page);
  await button(page, "Add task").click();
  await page.getByLabel("Shell command").fill("./weekly-report.sh");
  // A blinking cursor and focus ring would hide what the form normally looks like.
  await page.getByLabel("Shell command").blur();
}

async function openRepeat(page) {
  await addTask(page);
  await page.getByLabel("Repeat").click();
}

const repeat = (label) => async (page) => {
  await addTask(page);
  await page.getByLabel("Repeat").click();
  await page.getByRole("option", { name: label }).click();
  await page.getByRole("listbox").waitFor({ state: "hidden" });
  await page.evaluate(() => document.activeElement?.blur());
};

async function removeTask(page) {
  await openReports(page);
  await button(page, "Remove ./sync-orders.sh").click();
}

const save = (command) => async (page) => {
  await addTask(page);
  if (command) await command(page);
  await button(page, "Add to configuration").click();
  await button(page, "Save configuration").click();
  await page.evaluate(() => document.activeElement?.blur());
};

async function impossibleHour(page) {
  await page.getByLabel("Repeat").click();
  await page.getByRole("option", { name: "Custom cron" }).click();
  await page.getByLabel("Cron expression").fill("0 25 * * *");
}

async function openSource(page) {
  await openReports(page);
  await page.getByText("Configuration source").click();
  await page.evaluate(() => document.activeElement?.blur());
}

// A narrow window that still shows the sidebar beside the page.
const NARROW = { width: 820, height: 800 };
const PHONE = { width: 390, height: 844 };

const SIDEBAR = ["N01", "N02", "N04"];
const PAGE = ["P01", "P02"];
const screens = {
  "Start screen": { path: "/", parts: [...SIDEBAR, ...PAGE, "P03"] },
  "Open directory": {
    prepare: openReports,
    viewport: { width: 1280, height: 1120 },
    parts: [...SIDEBAR, ...PAGE, "C01", "C02", "T01", "T02", "T03", "C03", "C05", "P04"],
  },
  "New task": {
    prepare: repeat("Days of the week"),
    viewport: { width: 1280, height: 1700 },
    parts: ["T01", "T02", "T05", "S01", "S04", "S06", "C05"],
  },
  "Saved configuration": {
    prepare: async (page) => {
      await save()(page);
      await page.getByText("Configuration source").click();
      await page.evaluate(() => document.activeElement?.blur());
    },
    viewport: { width: 1280, height: 1560 },
    parts: ["C01", "C02", "T01", "T02", "C04", "C05", "M03"],
  },
  "Directory without tasks": {
    path: "/?state=empty",
    prepare: openReports,
    viewport: { width: 1280, height: 920 },
    parts: ["C01", "C02", "T01", "T04", "C03", "C05"],
  },
  "Loading failure": { path: "/?state=locked", parts: ["N01", "N04", ...PAGE, "M01"] },
  Phone: { prepare: openReports, viewport: PHONE, parts: ["N05", ...PAGE, "C01", "C02"] },
};

const captures = {
  N01: { source: `${DASHBOARD}#<aside className="sidebar"`, target: ".sidebar", viewport: SHORT, spotlight: true },
  N02: {
    source: `${DASHBOARD}#<div className="sidebar-section">`,
    target: ".sidebar-section",
    prepare: openReports,
    spotlight: true,
  },
  N03: {
    source: `${DASHBOARD}#{directories.length === 0 && (`,
    path: "/?state=untracked",
    target: ".sidebar-section",
    spotlight: true,
  },
  N04: { source: `${DASHBOARD}#<div className="sidebar-note">`, target: ".sidebar-note", spotlight: true },
  N05: {
    source: `${DASHBOARD}#<aside className="sidebar"`,
    target: ".sidebar",
    prepare: openReports,
    viewport: PHONE,
    spotlight: true,
  },
  P01: {
    source: `${DASHBOARD}#<header className="page-heading">`,
    target: ".page-heading",
    viewport: { width: 1051, height: 800 },
    spotlight: true,
  },
  P02: {
    source: `${DASHBOARD}#<form`,
    target: ".directory-form",
    prepare: openReports,
    viewport: NARROW,
    spotlight: true,
  },
  P03: {
    source: `${DASHBOARD}#<section className="empty-state">`,
    target: ".empty-state",
    viewport: NARROW,
    spotlight: true,
  },
  P04: {
    source: "web/style.css#button:disabled {",
    target: ".configuration-actions button:disabled",
    prepare: openReports,
    viewport: NARROW,
    spotlight: true,
  },
  T01: {
    source: `${TASKS}#<div className="section-heading">`,
    target: ".section-heading",
    prepare: openReports,
    viewport: NARROW,
    spotlight: true,
  },
  T02: {
    source: `${TASKS}#<Card role="article"`,
    target: '.task-list > [data-slot="card"]:first-child',
    prepare: openReports,
    viewport: NARROW,
    spotlight: true,
  },
  T03: {
    source: [`${TASKS}#<div className="task-timing">`, `${SCHEDULES}#export function describeSchedule`],
    target: '.task-list > [data-slot="card"]:first-child .task-timing',
    prepare: openReports,
    viewport: NARROW,
    spotlight: true,
  },
  T04: {
    source: `${TASKS}#{tasks.length === 0 && !editing && (`,
    path: "/?state=empty",
    target: ".tasks .empty-state",
    prepare: openReports,
    viewport: NARROW,
    spotlight: true,
  },
  T05: { source: `${TASKS}#<form`, target: ".task-form", prepare: addTask, viewport: NARROW, spotlight: true },
  S01: {
    source: `${SCHEDULE}#<fieldset className="schedule-editor"`,
    target: ".schedule-editor",
    prepare: addTask,
    viewport: NARROW,
    spotlight: true,
  },
  S02: {
    source: [`${SCHEDULE}#const frequencyLabels = {`, `${SCHEDULES}#export const frequencies`],
    target: '[data-slot="select-content"]',
    prepare: openRepeat,
    viewport: NARROW,
  },
  S03: {
    source: [`${SCHEDULE}#{schedule.frequency === "minutes" && (`, `${SCHEDULES}#export const minuteIntervals`],
    target: ".schedule-fields",
    prepare: repeat("Every few minutes"),
    viewport: NARROW,
    spotlight: true,
  },
  S04: {
    source: `${SCHEDULE}#{schedule.frequency === "weekly" && (`,
    target: ".weekday-picker",
    prepare: repeat("Days of the week"),
    viewport: NARROW,
    spotlight: true,
  },
  S05: {
    source: `${SCHEDULE}#{schedule.frequency === "custom" && (`,
    target: ".schedule-editor > .field",
    prepare: repeat("Custom cron"),
    viewport: NARROW,
    spotlight: true,
  },
  S06: {
    source: [`${SCHEDULE}#<div className="schedule-preview"`, `${SCHEDULES}#export function describeSchedule`],
    target: ".schedule-preview",
    prepare: addTask,
    viewport: NARROW,
    spotlight: true,
  },
  C01: {
    source: `${DASHBOARD}#<div className="configuration-heading">`,
    target: ".configuration-heading > div:first-child",
    prepare: removeTask,
    viewport: NARROW,
    spotlight: true,
  },
  C02: {
    source: `${DASHBOARD}#<div className="status-badges">`,
    target: ".status-badges",
    prepare: removeTask,
    viewport: NARROW,
    spotlight: true,
  },
  C03: {
    source: `${DASHBOARD}#<summary>`,
    target: ".source-editor",
    prepare: openReports,
    viewport: NARROW,
    spotlight: true,
  },
  C04: {
    source: `${DASHBOARD}#<details className="source-editor">`,
    target: ".source-editor",
    prepare: openSource,
    viewport: NARROW,
    spotlight: true,
  },
  C05: {
    source: `${DASHBOARD}#<section className="configuration-actions"`,
    target: ".configuration-actions",
    prepare: openReports,
    viewport: NARROW,
    spotlight: true,
  },
  M01: {
    source: `${DASHBOARD}#{directoriesError !== null && (`,
    path: "/?state=locked",
    target: '[data-slot="alert"]',
    viewport: NARROW,
    spotlight: true,
  },
  M02: {
    source: `${DASHBOARD}#<p className="request-status"`,
    path: "/?state=slow",
    target: ".request-status",
    prepare: save(),
    viewport: NARROW,
    spotlight: true,
  },
  M03: {
    source: `${DASHBOARD}#<p className="request-status"`,
    target: '.request-status[role="status"]',
    prepare: save(),
    viewport: NARROW,
    spotlight: true,
  },
  M04: {
    source: [`${DASHBOARD}#<p className="request-status"`, `${DASHBOARD}#function errorText`],
    path: "/?state=invalid",
    target: '.request-status[role="alert"]',
    prepare: save(impossibleHour),
    viewport: NARROW,
    spotlight: true,
  },
};

// The page's own color fills the edges of pictures that don't have the shape of the frame.
const BACKGROUND = "#0a0a0a";

export default {
  url: "http://127.0.0.1:48917",
  // The files the executable embeds. `just web glossary` builds them first.
  serve: [
    "uv",
    "run",
    "--no-project",
    "python",
    "-m",
    "http.server",
    "48917",
    "--bind",
    "127.0.0.1",
    "--directory",
    "cmd/cron-person/dashboard-assets",
  ],
  root: new URL("../..", import.meta.url),
  scale: 2,
  setup,
  // The stylesheet, the component library's version and the theme around the page.
  shared: ["web/style.css", 'web/package.json#"@alexgorbatchev/shadcn"', "web/main.tsx"],
  screens,
  captures: Object.fromEntries(
    Object.entries(captures).map(([code, capture]) => [code, { background: BACKGROUND, ...capture }]),
  ),
};
