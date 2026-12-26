import { useEffect, useState } from "react";
import type { JSX } from "react";
import {
  Alert,
  AlertActions,
  AlertDescription,
  AlertTitle,
  Badge,
  Button,
  IconText,
  Input,
  Label,
  Textarea,
} from "@alexgorbatchev/shadcn";
import { CalendarClock, CircleAlert, Folder, LayoutList, RotateCcw, ShieldCheck } from "lucide-react";
import { readDirectories, readDocument, request } from "../api";
import type { IDirectory, IDocument } from "../api";
import { TaskEditor } from "./TaskEditor";

interface IMessage {
  kind: "saved" | "error" | "result";
  text: string;
}
type Work = () => Promise<void>;
function errorText(error: unknown): string {
  return error instanceof Error ? error.message : "Request failed";
}
export function Dashboard(): JSX.Element {
  const [directories, setDirectories] = useState<IDirectory[]>([]);
  const [directoriesError, setDirectoriesError] = useState<string | null>(null);
  const [path, setPath] = useState("");
  const [doc, setDoc] = useState<IDocument | null>(null);
  const [documentVersion, setDocumentVersion] = useState(0);
  const [content, setContent] = useState("");
  const [message, setMessage] = useState<IMessage | null>(null);
  const [isBusy, setIsBusy] = useState(true);
  const [isEditing, setIsEditing] = useState(false);
  const hasChanges = doc !== null && content !== doc.content;
  function updateContent(next: string): void {
    setContent(next);
    setMessage(null);
  }
  async function refresh(): Promise<void> {
    setDirectories(readDirectories(await request("directories")));
    setDirectoriesError(null);
  }
  async function retryDirectories(): Promise<void> {
    setIsBusy(true);
    try {
      await refresh();
    } catch (error) {
      setDirectoriesError(errorText(error));
    } finally {
      setIsBusy(false);
    }
  }
  async function load(dir: string): Promise<void> {
    const next = readDocument(await request(`document?dir=${encodeURIComponent(dir)}`));
    setDoc(next);
    setDocumentVersion((version) => version + 1);
    setContent(next.content);
    setPath(dir);
    setIsEditing(false);
  }
  async function action(work: Work): Promise<void> {
    setIsBusy(true);
    setMessage(null);
    try {
      await work();
    } catch (error) {
      setMessage({ kind: "error", text: errorText(error) });
    } finally {
      setIsBusy(false);
    }
  }
  function canLeave(): boolean {
    return (!hasChanges && !isEditing) || window.confirm("Discard unsaved changes?");
  }
  useEffect(() => {
    let isActive = true;
    void request("directories")
      .then((value) => {
        if (isActive) setDirectories(readDirectories(value));
      })
      .catch((error) => {
        if (isActive) setDirectoriesError(errorText(error));
      })
      .finally(() => {
        if (isActive) setIsBusy(false);
      });
    return () => {
      isActive = false;
    };
  }, []);
  useEffect(() => {
    function warn(event: BeforeUnloadEvent): void {
      event.preventDefault();
    }
    if (hasChanges || isEditing) window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [hasChanges, isEditing]);
  return (
    <main className="dashboard" data-testid="Dashboard">
      <aside className="sidebar" aria-label="Dashboard navigation">
        <div className="brand">
          <CalendarClock size={25} />
          <span>
            cron-person<span className="brand-caption">LOCAL SCHEDULER</span>
          </span>
        </div>
        <div className="nav-current">
          <LayoutList size={18} />
          Tasks
        </div>
        <div className="sidebar-section">
          <h2>Tracked directories {directoriesError === null && <span>{directories.length}</span>}</h2>
          <nav aria-label="Tracked directories">
            {directories.map((directory) => (
              <Button
                variant="ghost"
                key={directory.dir}
                type="button"
                disabled={isBusy}
                aria-current={doc?.dir === directory.dir ? "page" : undefined}
                onClick={() => {
                  if (canLeave()) void action(() => load(directory.dir));
                }}
              >
                <Folder size={16} />
                <span title={directory.dir}>{directory.dir.split(/[\\/]/).filter(Boolean).pop() || directory.dir}</span>
              </Button>
            ))}
          </nav>
          {directories.length === 0 && (
            <p>
              {directoriesError === null
                ? "Allowed configurations appear here. Open a directory to get started."
                : "Not loaded."}
            </p>
          )}
        </div>
        <div className="sidebar-note">
          <IconText gap="md" startEnhancer={<ShieldCheck size={18} />}>
            Local configuration.
            <br />
            Explicit authorization.
          </IconText>
        </div>
      </aside>
      <div className="dashboard-content">
        <header className="page-heading">
          <div>
            <p className="eyebrow">DASHBOARD / TASKS</p>
            <h1>Your schedules, in plain English.</h1>
            <p>Choose when. Tell it what to run.</p>
          </div>
          <span className="local-badge">
            <Badge variant="outline">Local dashboard</Badge>
          </span>
        </header>
        <form
          className="directory-form"
          onSubmit={(event) => {
            event.preventDefault();
            if (canLeave()) void action(() => load(path));
          }}
        >
          <Label htmlFor="directory">Configuration directory</Label>
          <div className="directory-controls">
            <Input
              id="directory"
              value={path}
              onChange={(event) => setPath(event.target.value)}
              placeholder="/absolute/path/to/project"
              required
            />
            <Button type="submit" variant="outline" disabled={isBusy}>
              Open directory
            </Button>
          </div>
        </form>
        {directoriesError !== null && (
          <Alert variant="destructive">
            <CircleAlert aria-hidden="true" />
            <AlertTitle>Could not load the tracked directories</AlertTitle>
            <AlertDescription>{directoriesError}</AlertDescription>
            <AlertActions>
              <Button variant="outline" disabled={isBusy} onClick={() => void retryDirectories()}>
                <RotateCcw data-icon="inline-start" aria-hidden="true" />
                Try again
              </Button>
            </AlertActions>
          </Alert>
        )}
        {doc ? (
          <>
            <div className="configuration-heading">
              <div>
                <h2>
                  <Folder size={18} />
                  {doc.dir.split(/[\\/]/).filter(Boolean).pop() || doc.dir}
                  <Badge variant="outline">.cronrc</Badge>
                </h2>
                <p className="directory-path">{doc.dir}</p>
              </div>
              <div className="status-badges">
                <Badge variant="secondary">{doc.status}</Badge>
                {hasChanges && <Badge variant="outline">Unsaved changes</Badge>}
              </div>
            </div>
            <TaskEditor
              key={documentVersion}
              content={content}
              onChange={updateContent}
              isDisabled={isBusy}
              onEditingChange={setIsEditing}
            />
            <details className="source-editor">
              <summary>
                Configuration source <span>Advanced · comments and environment variables</span>
              </summary>
              <div className="field">
                <Label htmlFor="content">Edit .cronrc source</Label>
                <Textarea
                  id="content"
                  rows={10}
                  disabled={isBusy || isEditing}
                  value={content}
                  onChange={(event) => updateContent(event.target.value)}
                />
                <p className="hint">Comments, environment assignments and advanced cron expressions are preserved.</p>
              </div>
            </details>
            <section className="configuration-actions" aria-label="Configuration actions">
              <div className="actions">
                <Button
                  disabled={isBusy || isEditing || !hasChanges}
                  onClick={() =>
                    void action(async () => {
                      await request("document", "PUT", { ...doc, content });
                      await load(doc.dir);
                      await refresh();
                      setMessage({ kind: "saved", text: "Saved. Use Allow to approve this configuration." });
                    })
                  }
                >
                  Save configuration
                </Button>
                <Button
                  variant="outline"
                  disabled={isBusy || hasChanges || isEditing}
                  onClick={() =>
                    void action(async () => {
                      await request("document", "POST", { ...doc, status: "allowed" });
                      await load(doc.dir);
                      await refresh();
                      setMessage({ kind: "result", text: "Configuration allowed." });
                    })
                  }
                >
                  Allow
                </Button>
                <Button
                  variant="outline"
                  disabled={isBusy || hasChanges || isEditing}
                  onClick={() =>
                    void action(async () => {
                      await request("document", "POST", { ...doc, status: "denied" });
                      await load(doc.dir);
                      await refresh();
                      setMessage({ kind: "result", text: "Configuration denied." });
                    })
                  }
                >
                  Deny
                </Button>
                <Button
                  variant="ghost"
                  disabled={isBusy}
                  onClick={() => {
                    if (window.confirm(`Delete ${doc.dir}/.cronrc and revoke its authorization?`))
                      void action(async () => {
                        await request("document", "DELETE", doc);
                        setDoc(null);
                        setContent("");
                        setIsEditing(false);
                        await refresh();
                        setMessage({ kind: "result", text: "Configuration deleted." });
                      });
                  }}
                >
                  Delete configuration
                </Button>
              </div>
              <p className="hint">
                {isEditing
                  ? "Apply or cancel the task edit before saving."
                  : "Save your changes, then Allow to authorize execution. Saving alone does not approve changes."}
              </p>
            </section>
          </>
        ) : directoriesError !== null ? null : (
          <section className="empty-state">
            <CalendarClock size={36} aria-hidden="true" />
            <h2>A simpler way to schedule.</h2>
            <p>
              Open an existing directory to create or edit its tasks.
              <br />
              Pick a schedule in plain English, or use custom cron.
            </p>
          </section>
        )}
        <p className="request-status" role={message?.kind === "error" ? "alert" : "status"}>
          {isBusy ? "Working…" : message?.text}
        </p>
      </div>
    </main>
  );
}
