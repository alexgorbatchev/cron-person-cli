import { useState } from "react";
import type { JSX } from "react";
import { Badge, Button, Card, Input, Label } from "@alexgorbatchev/shadcn";
import { Clock3, Plus, Terminal } from "lucide-react";
import { describeSchedule, readTasks, saveTask } from "../schedules";
import { ScheduleEditor } from "./ScheduleEditor";

interface ITaskEditorProps {
  content: string;
  onChange: (content: string) => void;
  isDisabled: boolean;
  onEditingChange: (isEditing: boolean) => void;
}
interface IEditingTask {
  index: number | null;
  schedule: string;
  command: string;
}
export function TaskEditor({ content, onChange, isDisabled, onEditingChange }: ITaskEditorProps): JSX.Element {
  const [editing, setEditing] = useState<IEditingTask | null>(null);
  const tasks = readTasks(content);
  function edit(next: IEditingTask | null): void {
    setEditing(next);
    onEditingChange(next !== null);
  }
  return (
    <section className="tasks" aria-label="Scheduled tasks" data-testid="TaskEditor">
      <div className="section-heading">
        <div>
          <h2>
            Scheduled tasks{" "}
            <span className="count">
              <Badge variant="secondary">{tasks.length}</Badge>
            </span>
          </h2>
          <p>Commands and when they run.</p>
        </div>
        <Button
          disabled={isDisabled || editing !== null}
          onClick={() => edit({ index: null, schedule: "0 9 * * *", command: "" })}
        >
          <Plus size={16} />
          Add task
        </Button>
      </div>
      <div className="task-list">
        {tasks.map((task) => (
          <Card role="article" key={task.index}>
            <div className="task-card-heading">
              <div className="command-heading">
                <Terminal size={18} aria-hidden="true" />
                <h3>{task.command}</h3>
              </div>
              <div className="actions">
                <Button
                  variant="outline"
                  disabled={isDisabled || editing !== null}
                  aria-label={`Edit ${task.command}`}
                  onClick={() => edit(task)}
                >
                  Edit
                </Button>
                <Button
                  variant="ghost"
                  disabled={isDisabled || editing !== null}
                  aria-label={`Remove ${task.command}`}
                  onClick={() =>
                    onChange(
                      content
                        .split("\n")
                        .filter((_, index) => index !== task.index)
                        .join("\n"),
                    )
                  }
                >
                  Remove
                </Button>
              </div>
            </div>
            <div className="task-timing">
              <Clock3 size={15} aria-hidden="true" />
              <span>{describeSchedule(task.schedule)}</span>
              <code>{task.schedule}</code>
            </div>
          </Card>
        ))}
      </div>
      {tasks.length === 0 && !editing && (
        <div className="empty-state">
          <Clock3 size={28} aria-hidden="true" />
          <h3>No scheduled tasks yet</h3>
          <p>Add a command and choose when it should run. No cron syntax required.</p>
        </div>
      )}
      {editing && (
        <form
          className="task-form"
          aria-label={editing.index === null ? "New task" : "Edit task"}
          onSubmit={(event) => {
            event.preventDefault();
            onChange(saveTask(content, editing.index, editing.schedule, editing.command));
            edit(null);
          }}
        >
          <h3>{editing.index === null ? "New task" : "Edit task"}</h3>
          <div className="field">
            <Label htmlFor="command">Shell command</Label>
            <Input
              id="command"
              required
              autoFocus
              placeholder="e.g. ./scripts/backup.sh"
              value={editing.command}
              onChange={(event) => setEditing({ ...editing, command: event.target.value })}
            />
            <p className="hint">Runs from this configuration’s directory.</p>
          </div>
          <ScheduleEditor
            value={editing.schedule}
            isDisabled={isDisabled}
            onChange={(schedule) => setEditing({ ...editing, schedule })}
          />
          <div className="actions">
            <Button type="submit" disabled={isDisabled || !editing.command.trim() || !editing.schedule.trim()}>
              {editing.index === null ? "Add to configuration" : "Apply changes"}
            </Button>
            <Button type="button" variant="outline" disabled={isDisabled} onClick={() => edit(null)}>
              Cancel
            </Button>
            <span className="hint">Save the configuration to keep these changes.</span>
          </div>
        </form>
      )}
    </section>
  );
}
