import type { Meta, StoryObj } from "@storybook/react";
import { expect, userEvent } from "storybook/test";
import { ScheduleEditor } from "../ScheduleEditor";
import { ScheduleHarness, selectOption } from "./helpers";
const meta: Meta<typeof ScheduleEditor> = {
  component: ScheduleEditor,
  title: "components/ScheduleEditor",
  render: (args) => <ScheduleHarness value={args.value} isDisabled={args.isDisabled} />,
};
export default meta;
type Story = StoryObj<typeof ScheduleEditor>;
export const Guided: Story = {
  args: { value: "0 9 * * *", isDisabled: false },
  play: async ({ canvas }) => {
    await selectOption(canvas.getByLabelText("Repeat"), "Every few minutes");
    await selectOption(canvas.getByLabelText("Every"), "15 minutes");
    await expect(canvas.getByLabelText("Generated cron")).toHaveTextContent("*/15 * * * *");
    await selectOption(canvas.getByLabelText("Repeat"), "Every hour");
    await userEvent.clear(canvas.getByLabelText("Minutes past the hour"));
    await userEvent.type(canvas.getByLabelText("Minutes past the hour"), "25");
    await expect(canvas.getByLabelText("Generated cron")).toHaveTextContent("25 * * * *");
    await selectOption(canvas.getByLabelText("Repeat"), "Every weekday");
    await expect(canvas.getByLabelText("Generated cron")).toHaveTextContent("0 9 * * 1-5");
    await userEvent.clear(canvas.getByLabelText("At time"));
    await userEvent.type(canvas.getByLabelText("At time"), "14:30");
    await expect(canvas.getByLabelText("Generated cron")).toHaveTextContent("30 14 * * 1-5");
    await selectOption(canvas.getByLabelText("Repeat"), "Days of the week");
    await userEvent.click(canvas.getByRole("checkbox", { name: "Fri" }));
    await expect(canvas.getByLabelText("Generated cron")).toHaveTextContent("30 14 * * 1,5");
    await userEvent.click(canvas.getByRole("checkbox", { name: "Mon" }));
    await expect(canvas.getByRole("checkbox", { name: "Fri" })).toHaveAttribute("aria-disabled", "true");
    await selectOption(canvas.getByLabelText("Repeat"), "Every month");
    await selectOption(canvas.getByLabelText("Day of the month"), "31");
    await expect(canvas.getByText(/Months without this day are skipped/)).toBeVisible();
    await expect(canvas.getByLabelText("Generated cron")).toHaveTextContent("30 14 31 * *");
  },
};
export const Custom: Story = {
  args: { value: "15 2 L * *", isDisabled: false },
  play: async ({ canvas }) => {
    await expect(canvas.getByLabelText("Cron expression")).toHaveValue("15 2 L * *");
    await userEvent.clear(canvas.getByLabelText("Cron expression"));
    await userEvent.type(canvas.getByLabelText("Cron expression"), "0 10 * * *");
    await expect(canvas.getByLabelText("Repeat")).toHaveTextContent("Custom cron");
    await expect(canvas.getByLabelText("Generated cron")).toHaveTextContent("0 10 * * *");
    await selectOption(canvas.getByLabelText("Repeat"), "Every day");
    await selectOption(canvas.getByLabelText("Repeat"), "Custom cron");
    await expect(canvas.getByLabelText("Cron expression")).toBeVisible();
  },
};
export const Disabled: Story = {
  args: { value: "@daily", isDisabled: true },
  play: async ({ canvas }) => {
    await expect(canvas.getByLabelText("Repeat")).toBeDisabled();
  },
};
