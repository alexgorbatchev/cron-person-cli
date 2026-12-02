import type { Meta, StoryObj } from "@storybook/react";
import { expect, spyOn, userEvent, waitFor } from "storybook/test";
import { http, HttpResponse } from "msw";
import { Dashboard } from "../Dashboard";
import { selectOption } from "./helpers";
import { factory_dashboardHandlers } from "./fixtures";
const meta: Meta<typeof Dashboard> = {
  component: Dashboard,
  title: "components/Dashboard",
  parameters: { msw: { handlers: factory_dashboardHandlers() } },
};
export default meta;
type Story = StoryObj<typeof Dashboard>;
export const SaveAndAuthorize: Story = {
  play: async ({ canvas }) => {
    await userEvent.click(await canvas.findByRole("button", { name: "reports" }));
    await userEvent.click(await canvas.findByRole("button", { name: "Edit ./report.sh" }));
    await expect(canvas.getByRole("button", { name: "Save configuration" })).toBeDisabled();
    await selectOption(canvas.getByLabelText("Repeat"), "Every weekday");
    await userEvent.click(canvas.getByRole("button", { name: "Apply changes" }));
    await expect(canvas.getByText("Unsaved changes")).toBeVisible();
    await expect(canvas.getByRole("button", { name: /^Allow$/ })).toBeDisabled();
    await userEvent.click(canvas.getByRole("button", { name: "Save configuration" }));
    await expect(await canvas.findByText("Saved. Use Allow to approve this configuration.")).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: /^Allow$/ }));
    await expect(await canvas.findByText("Configuration allowed.")).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: /^Deny$/ }));
    await expect(await canvas.findByText("Configuration denied.")).toBeVisible();
  },
};
export const SourceValidation: Story = {
  play: async ({ canvas }) => {
    await userEvent.type(canvas.getByLabelText("Configuration directory"), "/projects/reports");
    await userEvent.click(canvas.getByRole("button", { name: "Open directory" }));
    await userEvent.click(await canvas.findByText("Configuration source"));
    await userEvent.clear(canvas.getByLabelText("Edit .cronrc source"));
    await userEvent.type(canvas.getByLabelText("Edit .cronrc source"), "INVALID ./report.sh");
    await userEvent.click(canvas.getByRole("button", { name: "Save configuration" }));
    await expect(await canvas.findByRole("alert")).toHaveTextContent("Invalid cron expression");
    await expect(canvas.getByLabelText("Edit .cronrc source")).toHaveValue("INVALID ./report.sh");
  },
};
export const RequestFailure: Story = {
  parameters: {
    msw: { handlers: [http.get("/api/directories", () => new HttpResponse("Store unavailable", { status: 500 }))] },
  },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("alert")).toHaveTextContent("Store unavailable");
  },
};
export const Empty: Story = {
  parameters: { msw: { handlers: [http.get("/api/directories", () => HttpResponse.json([]))] } },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("A simpler way to schedule.")).toBeVisible();
  },
};
export const DiscardAndDelete: Story = {
  beforeEach: () => {
    const confirm = spyOn(window, "confirm").mockReturnValue(false);
    return () => confirm.mockRestore();
  },
  play: async ({ canvas }) => {
    await userEvent.click(await canvas.findByRole("button", { name: "reports" }));
    await userEvent.click(await canvas.findByRole("button", { name: "Edit ./report.sh" }));
    await expect(window.dispatchEvent(new Event("beforeunload", { cancelable: true }))).toBe(false);
    await userEvent.click(canvas.getByRole("button", { name: "reports" }));
    await expect(canvas.getByRole("form", { name: "Edit task" })).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Delete configuration" }));
    await expect(canvas.getByRole("form", { name: "Edit task" })).toBeVisible();
    spyOn(window, "confirm").mockReturnValue(true);
    await userEvent.click(canvas.getByRole("button", { name: "reports" }));
    await waitFor(() => expect(canvas.getByRole("button", { name: "Edit ./report.sh" })).toBeEnabled());
    await userEvent.click(canvas.getByRole("button", { name: "Delete configuration" }));
    await expect(await canvas.findByText("Configuration deleted.")).toBeVisible();
    await expect(canvas.getByText("A simpler way to schedule.")).toBeVisible();
  },
};
