import { useState } from "react";
import type { JSX } from "react";
import { userEvent, within } from "storybook/test";
import { ScheduleEditor } from "../ScheduleEditor";
import { TaskEditor } from "../TaskEditor";
export async function selectOption(control: HTMLElement, label: string): Promise<void> {
  await userEvent.click(control);
  await userEvent.click(await within(document.body).findByRole("option", { name: label }));
}
export function ScheduleHarness({ value = "0 9 * * *", isDisabled = false }): JSX.Element {
  const [expression, setExpression] = useState(value);
  return (
    <div>
      <ScheduleEditor value={expression} onChange={setExpression} isDisabled={isDisabled} />
      <output aria-label="Generated cron">{expression}</output>
    </div>
  );
}
export function TaskHarness({ content = "" }): JSX.Element {
  const [source, setSource] = useState(content);
  const [isEditing, setIsEditing] = useState(false);
  return (
    <div>
      <TaskEditor content={source} onChange={setSource} isDisabled={false} onEditingChange={setIsEditing} />
      <output aria-label="Configuration draft">{source}</output>
      <p>{isEditing ? "Editing" : "Ready"}</p>
    </div>
  );
}
