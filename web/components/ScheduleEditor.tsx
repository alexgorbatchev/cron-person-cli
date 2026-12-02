import { useId, useState } from "react";
import type { JSX } from "react";
import { Input, Label } from "@alexgorbatchev/shadcn";
import { describeSchedule, frequencies, minuteIntervals, readSchedule, weekdays, writeSchedule } from "../schedules";
import type { ISchedule } from "../schedules";

interface IScheduleEditorProps {
  value: string;
  onChange: (value: string) => void;
  isDisabled: boolean;
}
const frequencyLabels = {
  minutes: "Every few minutes",
  hourly: "Every hour",
  daily: "Every day",
  weekdays: "Every weekday",
  weekly: "Days of the week",
  monthly: "Every month",
  custom: "Custom cron",
};
export function ScheduleEditor({ value, onChange, isDisabled }: IScheduleEditorProps): JSX.Element {
  const id = useId();
  const [schedule, setSchedule] = useState(() => readSchedule(value));
  function update(next: ISchedule): void {
    setSchedule(next);
    onChange(writeSchedule(next));
  }
  return (
    <fieldset className="schedule-editor" disabled={isDisabled} data-testid="ScheduleEditor">
      <legend>When should it run?</legend>
      <div className="schedule-fields">
        <div className="field">
          <Label htmlFor={`${id}-frequency`}>Repeat</Label>
          <select
            id={`${id}-frequency`}
            value={schedule.frequency}
            onChange={(event) => {
              const frequency = frequencies.find((item) => item === event.target.value);
              if (frequency) update({ ...schedule, frequency, custom: value });
            }}
          >
            {frequencies.map((frequency) => (
              <option key={frequency} value={frequency}>
                {frequencyLabels[frequency]}
              </option>
            ))}
          </select>
        </div>
        {schedule.frequency === "minutes" && (
          <div className="field">
            <Label htmlFor={`${id}-interval`}>Every</Label>
            <select
              id={`${id}-interval`}
              value={schedule.interval}
              onChange={(event) => update({ ...schedule, interval: Number(event.target.value) })}
            >
              {minuteIntervals.map((interval) => (
                <option key={interval} value={interval}>
                  {interval} {interval === 1 ? "minute" : "minutes"}
                </option>
              ))}
            </select>
          </div>
        )}
        {schedule.frequency === "hourly" && (
          <div className="field">
            <Label htmlFor={`${id}-minute`}>Minutes past the hour</Label>
            <Input
              id={`${id}-minute`}
              type="number"
              min={0}
              max={59}
              required
              value={schedule.minute}
              onChange={(event) => update({ ...schedule, minute: Number(event.target.value) })}
            />
          </div>
        )}
        {["daily", "weekdays", "weekly", "monthly"].includes(schedule.frequency) && (
          <div className="field">
            <Label htmlFor={`${id}-time`}>At time</Label>
            <Input
              id={`${id}-time`}
              type="time"
              required
              value={schedule.time}
              onChange={(event) => update({ ...schedule, time: event.target.value })}
            />
          </div>
        )}
        {schedule.frequency === "monthly" && (
          <div className="field">
            <Label htmlFor={`${id}-day`}>Day of the month</Label>
            <select
              id={`${id}-day`}
              value={schedule.day}
              onChange={(event) => update({ ...schedule, day: Number(event.target.value) })}
            >
              {Array.from({ length: 31 }, (_, index) => index + 1).map((day) => (
                <option key={day} value={day}>
                  {day}
                </option>
              ))}
            </select>
          </div>
        )}
      </div>
      {schedule.frequency === "weekly" && (
        <fieldset className="weekday-picker">
          <legend>On these days</legend>
          {weekdays.map((day, index) => (
            <label key={day}>
              <input
                type="checkbox"
                checked={schedule.days.includes(index)}
                disabled={schedule.days.length === 1 && schedule.days.includes(index)}
                onChange={(event) =>
                  update({
                    ...schedule,
                    days: event.target.checked
                      ? [...schedule.days, index]
                      : schedule.days.filter((item) => item !== index),
                  })
                }
              />
              {day.slice(0, 3)}
            </label>
          ))}
        </fieldset>
      )}
      {schedule.frequency === "custom" && (
        <div className="field">
          <Label htmlFor={`${id}-custom`}>Cron expression</Label>
          <Input
            id={`${id}-custom`}
            required
            value={value}
            pattern="[^\r\n]+"
            onChange={(event) => update({ ...schedule, custom: event.target.value })}
            placeholder="0 9 * * 1-5"
          />
          <p className="hint">
            Five fields: minute, hour, day, month, weekday. Existing advanced schedules are preserved.
          </p>
        </div>
      )}
      <div className="schedule-preview" aria-live="polite">
        <strong>{describeSchedule(value)}</strong>
        <code>{value || "Enter a schedule"}</code>
      </div>
      <p className="hint">
        Uses the cron daemon’s timezone. Clock changes may skip or repeat a run.
        {schedule.frequency === "monthly" && schedule.day > 28 ? " Months without this day are skipped." : ""}
      </p>
    </fieldset>
  );
}
