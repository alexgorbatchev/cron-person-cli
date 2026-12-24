// Codes are permanent. Requests, links and media files all refer to them.
export const title = "cron-person Glossary";
export const intro =
  "Use a name or code to ask for changes, like “Make N01 narrower.” Each example lists what you can adjust.";
export const app = {
  name: "cron-person",
  href: "https://github.com/alexgorbatchev/cron-person-cli#5-open-the-dashboard-optional",
};

// The part of the interface each example shows, in CSS pixels.
export const size = { width: 480, height: 288 };

// The first letter of each code selects its group.
export const groups = {
  N: "Navigation",
  P: "Page",
  T: "Tasks",
  S: "Schedule",
  C: "Configuration",
  M: "Messages",
};

// Codes of removed entries. Never give one to something else.
export const retired = [];

export const entries = [
  {
    code: "N01",
    name: "Sidebar",
    description:
      "The column on the left with the application name, the current page, the tracked directories and a reminder about authorization. It stays beside the page on every window wider than a phone.",
    adjustments: [
      ["Width", "How much of the window it takes from the page."],
      ["Spacing", "The gaps between its four blocks."],
    ],
    keywords: "navigation menu left panel rail brand logo",
  },
  {
    code: "N02",
    name: "Tracked directories",
    description:
      "The list of directories whose configuration you have allowed, and how many there are. The open one is highlighted. Each row shows only the last part of the path; the full path appears on hover.",
    adjustments: [
      ["Row height", "How many directories fit without scrolling."],
      ["Highlight", "How strongly the open directory stands out."],
      ["Label", "How much of each path is shown."],
    ],
    keywords: "projects folders list selected active count",
  },
  {
    code: "N03",
    name: "No tracked directories",
    description: "The hint that replaces the list before any configuration is allowed. The count reads 0.",
    adjustments: [
      ["Wording", "What it tells a new user to do first."],
      ["Prominence", "Its text size and color against the rest of the sidebar."],
    ],
    keywords: "empty sidebar onboarding zero",
  },
  {
    code: "N04",
    name: "Authorization reminder",
    description:
      "The shield and two short lines at the bottom of the sidebar. They never change and do nothing when clicked.",
    adjustments: [
      ["Wording", "The promise it makes about how tasks are approved."],
      ["Position", "Whether it sticks to the bottom or follows the list."],
    ],
    keywords: "sidebar note footer shield local configuration explicit authorization security",
  },
  {
    code: "N05",
    name: "Phone header",
    description:
      "The sidebar on a phone: a bar across the top with the application name and a row of directories that scrolls sideways. The current page and the reminder are hidden.",
    adjustments: [
      ["Height", "How much of a small screen it takes before the page begins."],
      ["Directory width", "How many directories show before you have to scroll."],
    ],
    keywords: "mobile top bar small screen responsive narrow",
  },
  {
    code: "P01",
    name: "Page heading",
    description:
      "The title at the top of the page, with a small label above it and one sentence below. Wide windows add a “Local dashboard” badge on the right.",
    adjustments: [
      ["Title size", "How much room the heading takes above the work area."],
      ["Wording", "The headline, the label above it and the sentence below."],
    ],
    keywords: "title headline your schedules in plain english eyebrow breadcrumb hero",
  },
  {
    code: "P02",
    name: "Directory field",
    description:
      "The framed box for opening a directory by its absolute path. It stays at the top and shows the path of the directory that is open.",
    adjustments: [
      ["Layout", "Whether the button sits beside the field or below it, as on a phone."],
      ["Placeholder", "The example path shown while the field is empty."],
    ],
    keywords: "open directory form path input configuration directory",
  },
  {
    code: "P03",
    name: "Start screen",
    description: "The dashed box below the directory field while no directory is open.",
    adjustments: [
      ["Height", "The space above and below its text."],
      ["Wording", "How it explains what to do next."],
    ],
    keywords: "empty state welcome a simpler way to schedule landing",
  },
  {
    code: "P04",
    name: "Unavailable button",
    description:
      "How any button looks while it can't be used: gray text inside a dashed outline. It returns to normal as soon as its action makes sense again.",
    adjustments: [
      ["Contrast", "How readable the label stays."],
      ["Outline", "Whether a dashed line marks it, or only its color."],
    ],
    keywords: "disabled inactive grayed out greyed dashed locked state",
  },
  {
    code: "T01",
    name: "Tasks heading",
    description:
      "The line above the tasks with their number and the “Add task” button. The button is unavailable while a task is being edited.",
    adjustments: [
      ["Count", "Its shape and distance from the title."],
      ["Button emphasis", "How strongly “Add task” stands out from the rest."],
    ],
    keywords: "scheduled tasks count add new button section",
  },
  {
    code: "T02",
    name: "Task card",
    description: "One scheduled command, with buttons to edit or remove it. Below the line is when it runs.",
    adjustments: [
      ["Density", "The space inside each card, and so how many fit on a screen."],
      ["Buttons", "How prominent “Edit” and “Remove” are."],
    ],
    keywords: "job row item command cron entry",
  },
  {
    code: "T03",
    name: "Task timing",
    description:
      "The bottom row of a task card. It says when the command runs in plain English, with the cron expression at the right.",
    adjustments: [
      ["Expression", "Whether the cron expression shows, and where."],
      ["Text size", "How easy the schedule is to read next to the command."],
    ],
    keywords: "schedule description clock when plain english cron expression",
  },
  {
    code: "T04",
    name: "No tasks",
    description: "The dashed box shown when the open directory has no tasks yet.",
    adjustments: [
      ["Height", "The space above and below its text."],
      ["Wording", "How it invites you to add the first task."],
    ],
    keywords: "empty state no scheduled tasks yet blank",
  },
  {
    code: "T05",
    name: "Task form",
    description:
      "The panel below the tasks for adding or editing one. It asks for the command and the schedule. The rest of the task list is unavailable until you apply or cancel.",
    adjustments: [
      ["Position", "Whether it opens below the list or in place of the edited card."],
      ["Spacing", "The gaps between its fields, which decide whether it fits on one screen."],
    ],
    keywords: "new task edit task add editor dialog shell command",
  },
  {
    code: "S01",
    name: "Schedule editor",
    description:
      "The part of the task form that asks when the task runs. The fields beside “Repeat” change with the choice; every day needs only a time.",
    adjustments: [
      ["Field width", "Whether the fields share one row or wrap."],
      ["Default schedule", "What a new task starts with."],
    ],
    keywords: "when should it run frequency time picker daily",
  },
  {
    code: "S02",
    name: "Repeat menu",
    description:
      "The open list of ways to repeat a task, from every few minutes to custom cron. A tick marks the current choice.",
    adjustments: [
      ["Choices", "Which intervals are offered, and in what order."],
      ["Width", "Whether the list matches its field or its longest choice."],
    ],
    keywords: "frequency dropdown select options hourly weekday monthly",
  },
  {
    code: "S03",
    name: "Interval fields",
    description:
      "The two menus shown for “Every few minutes”: how the task repeats, and the number of minutes between runs.",
    adjustments: [
      ["Intervals", "Which numbers of minutes can be chosen."],
      ["Label", "The word above the second menu."],
    ],
    keywords: "every few minutes 15 frequency",
  },
  {
    code: "S04",
    name: "Day picker",
    description:
      "A row of checkboxes for the days of the week, shown for “Days of the week”. Chosen days are filled in, and the last one can't be cleared.",
    adjustments: [
      ["First day", "Whether the week starts on Sunday or Monday."],
      ["Day size", "How easy the days are to hit, and whether they fit on one row."],
    ],
    keywords: "weekday checkboxes monday weekly chips",
  },
  {
    code: "S05",
    name: "Custom cron field",
    description:
      "The field for typing a cron expression, shown for “Custom cron”, with a reminder of its five parts. Schedules the menus can't express open here.",
    adjustments: [
      ["Help text", "How much cron syntax it explains."],
      ["Typeface", "Whether the expression uses fixed-width letters."],
    ],
    keywords: "advanced raw expression five fields syntax",
  },
  {
    code: "S06",
    name: "Schedule preview",
    description:
      "The bar under the schedule fields that repeats the choice in plain English beside its cron expression. It updates as you type.",
    adjustments: [
      ["Emphasis", "The strength of its background and left edge."],
      ["Expression", "Whether the cron expression shows beside the sentence."],
    ],
    keywords: "summary result plain english live accent bar",
  },
  {
    code: "C01",
    name: "Configuration heading",
    description:
      "The name and full path of the open directory, with its status at the right. It appears above the tasks once a directory is open.",
    adjustments: [
      ["Name size", "How clearly it shows which directory you are editing."],
      ["Path", "Whether the full path shows below the name."],
    ],
    keywords: "directory title cronrc folder path project name",
  },
  {
    code: "C02",
    name: "Status badges",
    description:
      "Small labels for the state of the open configuration, such as “allowed”, “changed” or “unauthorized”. A second one appears while there are unsaved changes.",
    adjustments: [
      ["Color", "Whether each state has a color of its own."],
      ["Wording", "How each state is named."],
    ],
    keywords: "allowed changed unauthorized pill tag unsaved changes state",
  },
  {
    code: "C03",
    name: "Closed configuration source",
    description: "The closed row below the tasks that hides the raw text of the configuration.",
    adjustments: [
      ["Prominence", "How visible the advanced option is to someone who doesn't need it."],
      ["Wording", "The words that say what is inside."],
    ],
    keywords: "advanced disclosure collapsed accordion cronrc raw",
  },
  {
    code: "C04",
    name: "Open configuration source",
    description:
      "The same row when open, with the whole configuration as editable text, including comments and environment variables. Changes here and in the task list stay in step.",
    adjustments: [
      ["Height", "How many lines show before the text scrolls."],
      ["Typeface", "Whether columns line up in fixed-width letters."],
    ],
    keywords: "textarea raw text cronrc edit code comments environment variables",
  },
  {
    code: "C05",
    name: "Configuration actions",
    description:
      "The buttons at the bottom that save, allow, deny or delete the configuration. “Save configuration” wakes up when something has changed, and “Allow” and “Deny” when nothing has.",
    adjustments: [
      ["Emphasis", "Which button looks like the main one."],
      ["Delete", "How far the destructive action sits from the others, and whether it is red."],
    ],
    keywords: "save allow deny delete approve footer toolbar buttons disabled",
  },
  {
    code: "M01",
    name: "Loading failure",
    description:
      "The red alert below the directory field when the tracked directories can't be loaded. It gives the reason and a button to try again. The sidebar says “Not loaded.” meanwhile.",
    adjustments: [
      ["Placement", "Whether it sits in the page or beside the empty list."],
      ["Emphasis", "How much of it is red."],
    ],
    keywords: "error alert could not load retry try again unauthorized",
  },
  {
    code: "M02",
    name: "Working message",
    description:
      "The word at the bottom of the page while the dashboard loads or saves. Every button is unavailable meanwhile.",
    adjustments: [
      ["Position", "How close it is to the button that was pressed."],
      ["Indicator", "Whether a spinner or progress bar goes with the word."],
    ],
    keywords: "loading busy progress spinner wait pending",
  },
  {
    code: "M03",
    name: "Result message",
    description:
      "The line at the bottom of the page that confirms what was saved, allowed, denied or deleted. It stays until your next action or change.",
    adjustments: [
      ["Position", "How close it is to the button that was pressed."],
      ["Emphasis", "Whether success has its own color or icon."],
    ],
    keywords: "saved success confirmation toast status notification",
  },
  {
    code: "M04",
    name: "Error message",
    description:
      "The same line in red when an action fails, with the reason. A rejected schedule names the line at fault.",
    adjustments: [
      ["Position", "Whether it appears at the bottom or beside the faulty task."],
      ["Wording", "How plainly it says what to fix."],
    ],
    keywords: "failed invalid cron schedule red validation problem",
  },
];

export function matches(entry, query, group = "") {
  if (!entry.code.startsWith(group)) return false;
  const { code, name, description, adjustments, keywords = "" } = entry;
  const text = normalize([code, groups[code[0]], name, description, ...adjustments.flat(), keywords].join(" "));
  return normalize(query)
    .split(/\s+/)
    .every((word) => text.includes(word));
}

function normalize(text) {
  return text.toLowerCase().replaceAll(/[#-]/g, " ").trim();
}
