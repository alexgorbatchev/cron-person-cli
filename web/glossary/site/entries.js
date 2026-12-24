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
      ["Width", "Fixed on wide windows and narrower on smaller ones; it could collapse to icons."],
      ["Reminder", "Pinned to the bottom now; it could follow the directories."],
    ],
    keywords: "navigation menu left panel rail brand logo",
  },
  {
    code: "N02",
    name: "Tracked directories",
    description:
      "The list of directories whose configuration you have allowed, and how many there are. The open one is highlighted. Each row shows only the last part of the path; the full path appears on hover.",
    adjustments: [
      ["Label", "Only the last folder name now; it could add the parent folder when two names match."],
      ["Order", "As the dashboard lists them; it could put the last opened first."],
      ["Status", "Rows look alike now; each could show whether its configuration has changed."],
    ],
    keywords: "projects folders list selected active count",
  },
  {
    code: "N03",
    name: "No tracked directories",
    description: "The hint that replaces the list before any configuration is allowed. The count reads 0.",
    adjustments: [["Action", "Only text now; it could hold a button that jumps to the directory field."]],
    keywords: "empty sidebar onboarding zero",
  },
  {
    code: "N04",
    name: "Authorization reminder",
    description:
      "The shield and two short lines at the bottom of the sidebar. They never change and do nothing when clicked.",
    adjustments: [
      ["Presence", "Always there on wide windows; it could disappear once a directory is allowed."],
      ["Link", "Plain text now; it could open an explanation of how approval works."],
    ],
    keywords: "sidebar note footer shield local configuration explicit authorization security",
  },
  {
    code: "N05",
    name: "Phone header",
    description:
      "The sidebar on a phone: a bar across the top with the application name and a row of directories that scrolls sideways. The current page and the reminder are hidden.",
    adjustments: [
      ["Height", "The name and the directories take two rows; they could share one."],
      ["Position", "Scrolls away with the page; it could stay at the top."],
    ],
    keywords: "mobile top bar small screen responsive narrow",
  },
  {
    code: "P01",
    name: "Page heading",
    description:
      "The title at the top of the page, with a small label above it and one sentence below. Wide windows add a “Local dashboard” badge on the right.",
    adjustments: [
      ["Height", "Three lines of text now; the title alone would bring the tasks higher."],
      ["Presence", "Shown on every visit; it could shrink once a directory is open."],
    ],
    keywords: "title headline your schedules in plain english eyebrow breadcrumb hero",
  },
  {
    code: "P02",
    name: "Directory field",
    description:
      "The framed box for opening a directory by its absolute path. It stays at the top and shows the path of the directory that is open.",
    adjustments: [
      ["Presence", "Always open at full size; it could fold away once a directory is open."],
      ["Input", "You type the whole path now; it could suggest folders."],
      ["Button", "Beside the field here and below it on a phone; Enter alone could do."],
    ],
    keywords: "open directory form path input configuration directory",
  },
  {
    code: "P03",
    name: "Start screen",
    description: "The dashed box below the directory field while no directory is open.",
    adjustments: [
      ["Action", "Only text now; it could offer the tracked directories to open."],
      ["Height", "Roomy now; a single line would do for returning users."],
    ],
    keywords: "empty state welcome a simpler way to schedule landing",
  },
  {
    code: "P04",
    name: "Unavailable button",
    description:
      "How any button looks while it can't be used: gray text inside a dashed outline. It returns to normal as soon as its action makes sense again.",
    adjustments: [
      ["Outline", "Dashed now; it could keep a solid line and only fade."],
      ["Reason", "It doesn't say why it is unavailable; a hint could appear on hover."],
    ],
    keywords: "disabled inactive grayed out greyed dashed locked state",
  },
  {
    code: "T01",
    name: "Tasks heading",
    description:
      "The line above the tasks with their number and the “Add task” button. The button is unavailable while a task is being edited.",
    adjustments: [
      ["Button position", "At the right of the heading; it could follow the last task, where the form opens."],
      ["Count", "A small badge beside the title; it could be part of the sentence below."],
    ],
    keywords: "scheduled tasks count add new button section",
  },
  {
    code: "T02",
    name: "Task card",
    description: "One scheduled command, with buttons to edit or remove it. Below the line is when it runs.",
    adjustments: [
      ["Density", "Two rows and a dividing line now; it could be one row per task."],
      ["Buttons", "Always visible; they could appear only on hover."],
      ["Order", "As written in the configuration; it could be by the next run."],
    ],
    keywords: "job row item command cron entry",
  },
  {
    code: "T03",
    name: "Task timing",
    description:
      "The bottom row of a task card. It says when the command runs in plain English, with the cron expression at the right.",
    adjustments: [
      ["Cron expression", "Always shown at the right; it could appear only on hover."],
      ["Next run", "Says only the rule now; it could add when the task runs next."],
    ],
    keywords: "schedule description clock when plain english cron expression",
  },
  {
    code: "T04",
    name: "No tasks",
    description: "The dashed box shown when the open directory has no tasks yet.",
    adjustments: [
      ["Action", "Only text now; it could hold its own “Add task” button."],
      ["Examples", "None now; it could offer a few ready-made tasks."],
    ],
    keywords: "empty state no scheduled tasks yet blank",
  },
  {
    code: "T05",
    name: "Task form",
    description:
      "The panel below the tasks for adding or editing one. It asks for the command and the schedule. The rest of the task list is unavailable until you apply or cancel.",
    adjustments: [
      ["Position", "Opens below the last task; it could open in place of the card being edited."],
      ["Order", "The command comes first; the schedule could."],
    ],
    keywords: "new task edit task add editor dialog shell command",
  },
  {
    code: "S01",
    name: "Schedule editor",
    description:
      "The part of the task form that asks when the task runs. The fields beside “Repeat” change with the choice; every day needs only a time. A line at the end warns about time zones and clock changes.",
    adjustments: [
      ["Layout", "Two fields side by side here; they could always be stacked."],
      ["Starting choice", "A new task runs every day; it could start with no choice."],
    ],
    keywords: "when should it run frequency time picker daily",
  },
  {
    code: "S02",
    name: "Repeat menu",
    description:
      "The open list of ways to repeat a task, from every few minutes to custom cron. A tick marks the current choice.",
    adjustments: [
      ["Order", "From most to least often, with custom last; the most used could come first."],
      ["Choices", "Seven now; it could add every few hours."],
    ],
    keywords: "frequency dropdown select options hourly weekday monthly",
  },
  {
    code: "S03",
    name: "Interval fields",
    description:
      "The two menus shown for “Every few minutes”: how the task repeats, and the number of minutes between runs.",
    adjustments: [
      ["Input", "A menu of set numbers now; it could be a field for any number of minutes."],
      ["Layout", "Two menus now; they could read as one sentence."],
    ],
    keywords: "every few minutes 15 frequency",
  },
  {
    code: "S04",
    name: "Day picker",
    description:
      "A row of checkboxes for the days of the week, shown for “Days of the week”. Chosen days are filled in, and the last one can't be cleared.",
    adjustments: [
      ["First day", "The week starts on Sunday; it could start on Monday."],
      ["Shape", "A box with a checkbox for each day; it could be one row of plain toggles."],
    ],
    keywords: "weekday checkboxes monday weekly chips",
  },
  {
    code: "S05",
    name: "Custom cron field",
    description:
      "The field for typing a cron expression, shown for “Custom cron”, with a reminder of its five parts. Schedules the menus can't express open here.",
    adjustments: [
      ["Input", "One field for the whole expression; it could be five small ones."],
      ["Typeface", "The same letters as other fields; fixed-width ones would line up with the preview."],
    ],
    keywords: "advanced raw expression five fields syntax",
  },
  {
    code: "S06",
    name: "Schedule preview",
    description:
      "The bar under the schedule fields that repeats the choice in plain English beside its cron expression. It updates as you type.",
    adjustments: [
      ["Next runs", "Only the rule now; it could list the next few run times."],
      ["Position", "Below the fields; it could sit above them as the heading."],
    ],
    keywords: "summary result plain english live accent bar",
  },
  {
    code: "C01",
    name: "Configuration heading",
    description:
      "The name and full path of the open directory, above its tasks. The status badges are at its right, or below it on a phone.",
    adjustments: [
      ["Path", "Always shown in full below the name; it could appear only on hover."],
      ["Link", "Plain text now; clicking the path could copy it."],
    ],
    keywords: "directory title cronrc folder path project name",
  },
  {
    code: "C02",
    name: "Status badges",
    description:
      "Small labels for the state of the open configuration, such as “allowed”, “changed” or “unauthorized”. A second one appears while there are unsaved changes.",
    adjustments: [
      ["Color", "Every state looks the same now; “changed” and “unauthorized” could stand out."],
      ["Names", "The program's own words, such as “missing_cronrc”; they could be plain English."],
      ["Position", "At the right of the name; it could sit beside the buttons that change it."],
    ],
    keywords: "allowed changed unauthorized pill tag unsaved changes state",
  },
  {
    code: "C03",
    name: "Closed configuration source",
    description: "The closed row below the tasks that hides the raw text of the configuration.",
    adjustments: [
      ["Position", "Between the tasks and the buttons; it could move below the buttons."],
      ["Starting state", "Closed each time; it could stay as you left it."],
    ],
    keywords: "advanced disclosure collapsed accordion cronrc raw",
  },
  {
    code: "C04",
    name: "Open configuration source",
    description:
      "The same row when open, with the whole configuration as editable text, including comments and environment variables. Changes here and in the task list stay in step.",
    adjustments: [
      ["Typeface", "The same letters as the page; fixed-width ones would line up the schedules."],
      ["Height", "A set number of lines, and you can drag it taller; it could grow with the text."],
    ],
    keywords: "textarea raw text cronrc edit code comments environment variables",
  },
  {
    code: "C05",
    name: "Configuration actions",
    description:
      "The buttons at the bottom that save, allow, deny or delete the configuration. “Save configuration” wakes up when something has changed, and “Allow” and “Deny” when nothing has. The line below says what to do next.",
    adjustments: [
      ["Position", "At the end of the page; it could stay in view while you scroll."],
      ["Delete", "Beside the others and in the same style; it could be red and set apart."],
      ["Save and allow", "Two steps now; one button could do both."],
    ],
    keywords: "save allow deny delete approve footer toolbar buttons disabled",
  },
  {
    code: "M01",
    name: "Loading failure",
    description:
      "The red alert below the directory field when the tracked directories can't be loaded. It gives the reason and a button to try again. The sidebar says “Not loaded.” meanwhile.",
    adjustments: [
      ["Position", "In the page below the directory field; it could be in the sidebar, where the list is missing."],
      ["Retry", "Only when you press the button; it could also try again by itself."],
    ],
    keywords: "error alert could not load retry try again unauthorized",
  },
  {
    code: "M02",
    name: "Working message",
    description:
      "The word at the bottom of the page while the dashboard loads or saves. Every button is unavailable meanwhile.",
    adjustments: [
      ["Position", "At the end of the page; it could show inside the button you pressed."],
      ["Indicator", "Only a word now; it could be a spinner."],
    ],
    keywords: "loading busy progress spinner wait pending",
  },
  {
    code: "M03",
    name: "Result message",
    description:
      "The line at the bottom of the page that confirms what was saved, allowed, denied or deleted. It stays until your next action or change.",
    adjustments: [
      ["Position", "At the end of the page; it could appear beside the status."],
      ["Duration", "Stays until you do something else; it could fade after a few seconds."],
    ],
    keywords: "saved success confirmation toast status notification",
  },
  {
    code: "M04",
    name: "Error message",
    description:
      "The same line in red when an action fails, with the reason. A rejected schedule names the line at fault.",
    adjustments: [
      ["Position", "At the end of the page; it could appear on the task at fault."],
      ["Detail", "The exact message from the check; it could say in plain words what to fix."],
    ],
    keywords: "failed invalid cron schedule red validation problem",
  },
];
