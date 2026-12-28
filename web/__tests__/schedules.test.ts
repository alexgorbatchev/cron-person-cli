import { describe, expect, test } from "bun:test";
import { describeSchedule, readSchedule, readTasks, saveTask, writeSchedule } from "../schedules";
describe("guided schedules", () => {
  test.each(["* * * * *", "*/15 * * * *", "25 * * * *", "0 9 * * *", "30 17 * * 1-5", "5 8 * * 1,5", "0 0 31 * *"])(
    "round trips %s",
    (expression) => {
      expect(writeSchedule(readSchedule(expression))).toBe(expression);
    },
  );
  test.each([
    "@yearly",
    "0 9 1 JAN *",
    "0 9 * * MON-FRI",
    "0 9 1 * 1",
    "*/40 * * * *",
    "60 * * * *",
    "60 9 * * *",
    "0 24 * * *",
    "0 9 0 * *",
    "0 9 32 * *",
    "0 9 * * 7",
    "0 9 * * * extra",
    "",
    "0 9 *",
    "0 9 1-5 * *",
    "15 2 L * *",
  ])("preserves advanced or invalid input %s", (expression) => {
    expect(readSchedule(expression).frequency).toBe("custom");
    expect(writeSchedule(readSchedule(expression))).toBe(expression);
  });
  test.each([
    ["@daily", "0 0 * * *"],
    ["@midnight", "0 0 * * *"],
    ["@hourly", "0 * * * *"],
    ["@weekly", "0 0 * * 0"],
    ["@monthly", "0 0 1 * *"],
  ])("recognizes %s", (expression, result) => {
    expect(writeSchedule(readSchedule(expression))).toBe(result);
  });
  test("sorts days without mutating the selection", () => {
    const schedule = { ...readSchedule("0 9 * * 5,1"), days: [5, 1] };
    expect(writeSchedule(schedule)).toBe("0 9 * * 1,5");
    expect(schedule.days).toEqual([5, 1]);
  });
  test("describes a weekday schedule", () => {
    expect(describeSchedule("0 9 * * 1-5")).toBe("At 09:00, Monday through Friday");
  });
  test("does not pretend an invalid expression is valid", () => {
    expect(describeSchedule("invalid")).toContain("checked when you save");
  });
});
describe("configuration editing", () => {
  test("identifies source positions without consuming comments or assignments", () => {
    expect(readTasks("# Keep this\nMODE = value with spaces\n\n@daily echo daily\n15 2 L * * echo monthly\n")).toEqual([
      { index: 3, schedule: "@daily", command: "echo daily" },
      { index: 4, schedule: "15 2 L * *", command: "echo monthly" },
    ]);
  });
  test("keeps every untouched byte when replacing a task", () => {
    expect(saveTask("# Keep  \nMODE=1\n@daily echo old\n\n", 2, "@daily", "echo new")).toBe(
      "# Keep  \nMODE=1\n@daily echo new\n\n",
    );
  });
  test.each([
    ["", "@daily echo new\n"],
    ["# Keep", "# Keep\n@daily echo new\n"],
    ["# Keep\n\n", "# Keep\n\n@daily echo new\n"],
  ])("appends without trimming existing content", (content, expected) => {
    expect(saveTask(content, null, "@daily", "echo new")).toBe(expected);
  });
});
