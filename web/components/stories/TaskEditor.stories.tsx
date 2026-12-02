import type { Meta, StoryObj } from "@storybook/react";
import { expect, userEvent } from "storybook/test";
import { TaskEditor } from "../TaskEditor";
import { TaskHarness, selectOption } from "./helpers";
const meta: Meta<typeof TaskEditor> = {
  component: TaskEditor,
  title: "components/TaskEditor",
  render: (args) => <TaskHarness content={args.content} />,
};
export default meta;
type Story = StoryObj<typeof TaskEditor>;
export const Create: Story = {
  args: { content: "# Backup\nMODE=1\n" },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Add task" }));
    await expect(canvas.getByLabelText("Shell command")).toHaveFocus();
    await userEvent.type(canvas.getByLabelText("Shell command"), "./backup.sh");
    await selectOption(canvas.getByLabelText("Repeat"), "Every weekday");
    await userEvent.click(canvas.getByRole("button", { name: "Add to configuration" }));
    await expect(canvas.getByLabelText("Configuration draft")).toHaveTextContent(
      "# Backup MODE=1 0 9 * * 1-5 ./backup.sh",
    );
    await expect(canvas.queryByText("Editing")).not.toBeInTheDocument();
  },
};
export const EditAndRemove: Story = {
  args: { content: "# Keep\nMODE=1\n@daily ./backup.sh\n" },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Edit ./backup.sh" }));
    await userEvent.type(canvas.getByLabelText("Shell command"), " --full");
    await userEvent.click(canvas.getByRole("button", { name: "Apply changes" }));
    await expect(canvas.getByLabelText("Configuration draft")).toHaveTextContent("@daily ./backup.sh --full");
    await userEvent.click(canvas.getByRole("button", { name: "Remove ./backup.sh --full" }));
    await expect(canvas.getByLabelText("Configuration draft")).toHaveTextContent("# Keep MODE=1");
    await userEvent.click(canvas.getByRole("button", { name: "Add task" }));
    await userEvent.click(canvas.getByRole("button", { name: "Cancel" }));
    await expect(canvas.getByText("No scheduled tasks yet")).toBeVisible();
  },
};
