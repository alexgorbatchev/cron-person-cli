import cronstrue from "cronstrue";

export const frequencies = ["minutes", "hourly", "daily", "weekdays", "weekly", "monthly", "custom"] as const;
export type Frequency = (typeof frequencies)[number];
export const minuteIntervals = [1, 2, 3, 5, 10, 15, 20, 30];
export const weekdays = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
export interface ISchedule {
  frequency: Frequency;
  interval: number;
  time: string;
  minute: number;
  day: number;
  days: number[];
  custom: string;
}
export function readSchedule(expression: string): ISchedule {
  const initial: ISchedule = {
    frequency: "custom",
    interval: 15,
    time: "09:00",
    minute: 0,
    day: 1,
    days: [1],
    custom: expression,
  };
  const aliases: Record<string, string> = {
    "@hourly": "0 * * * *",
    "@daily": "0 0 * * *",
    "@midnight": "0 0 * * *",
    "@weekly": "0 0 * * 0",
    "@monthly": "0 0 1 * *",
  };
  const [minute, hour, day, month, week, extra] = (aliases[expression] ?? expression).trim().split(/\s+/);
  if (extra || month !== "*" || !minute || !hour || !day || !week) return initial;
  if (hour === "*" && day === "*" && week === "*") {
    if (minute === "*") return { ...initial, frequency: "minutes", interval: 1 };
    const interval = minute.match(/^\*\/(\d+)$/);
    if (interval && minuteIntervals.includes(Number(interval[1])))
      return { ...initial, frequency: "minutes", interval: Number(interval[1]) };
    if (/^\d+$/.test(minute) && Number(minute) < 60) return { ...initial, frequency: "hourly", minute: Number(minute) };
    return initial;
  }
  if (!/^\d+$/.test(minute) || Number(minute) > 59 || !/^\d+$/.test(hour) || Number(hour) > 23) return initial;
  const time = `${hour.padStart(2, "0")}:${minute.padStart(2, "0")}`;
  if (day === "*" && week === "*") return { ...initial, frequency: "daily", time };
  if (day === "*" && week === "1-5") return { ...initial, frequency: "weekdays", time };
  if (week === "*" && /^\d+$/.test(day) && Number(day) >= 1 && Number(day) <= 31)
    return { ...initial, frequency: "monthly", time, day: Number(day) };
  if (day === "*" && /^[0-6](,[0-6])*$/.test(week))
    return { ...initial, frequency: "weekly", time, days: [...new Set(week.split(",").map(Number))] };
  return initial;
}
export function writeSchedule(schedule: ISchedule): string {
  const [hour = "09", minute = "00"] = schedule.time.split(":");
  switch (schedule.frequency) {
    case "minutes":
      return `${schedule.interval === 1 ? "*" : `*/${schedule.interval}`} * * * *`;
    case "hourly":
      return `${schedule.minute} * * * *`;
    case "daily":
      return `${Number(minute)} ${Number(hour)} * * *`;
    case "weekdays":
      return `${Number(minute)} ${Number(hour)} * * 1-5`;
    case "weekly":
      return `${Number(minute)} ${Number(hour)} * * ${[...schedule.days].sort((left, right) => left - right).join(",")}`;
    case "monthly":
      return `${Number(minute)} ${Number(hour)} ${schedule.day} * *`;
    case "custom":
      return schedule.custom;
  }
}
export function describeSchedule(expression: string): string {
  try {
    return cronstrue.toString(expression, { use24HourTimeFormat: true, throwExceptionOnParseError: true });
  } catch {
    return "Custom schedule — checked when you save the configuration.";
  }
}
export interface ITask {
  index: number;
  schedule: string;
  command: string;
}
export function readTasks(content: string): ITask[] {
  return content.split("\n").flatMap((line, index) => {
    const text = line.trim();
    if (text.startsWith("#") || /^[A-Za-z_][A-Za-z0-9_]*\s*=/.test(text)) return [];
    const match = text.match(/^(@\S+|\S+\s+\S+\s+\S+\s+\S+\s+\S+)\s+(.+)$/);
    return match ? [{ index, schedule: match[1] ?? "", command: match[2] ?? "" }] : [];
  });
}
export function saveTask(content: string, index: number | null, schedule: string, command: string): string {
  const line = `${schedule.trim()} ${command.trim()}`;
  if (index === null) return `${content}${content && !content.endsWith("\n") ? "\n" : ""}${line}\n`;
  return content
    .split("\n")
    .map((value, position) => (position === index ? line : value))
    .join("\n");
}
