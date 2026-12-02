import { http, HttpResponse } from "msw";
import type { HttpHandler } from "msw";
import type { IDocument } from "../../api";
export function factory_dashboardHandlers(): HttpHandler[] {
  let document: IDocument = {
    dir: "/projects/reports",
    content: "# Reports\nMODE=1\n@daily ./report.sh\n",
    revision: "r1",
    status: "unauthorized",
  };
  return [
    http.get("/api/directories", () => HttpResponse.json([{ dir: document.dir }])),
    http.get("/api/document", () => HttpResponse.json(document)),
    http.put("/api/document", async ({ request }) => {
      const next: unknown = await request.json();
      if (typeof next !== "object" || next === null || !("content" in next) || typeof next.content !== "string")
        return new HttpResponse("Invalid content", { status: 400 });
      if (next.content.includes("INVALID")) return new HttpResponse("Invalid cron expression", { status: 400 });
      document = { ...document, content: next.content, revision: "r2", status: "modified" };
      return HttpResponse.json(document);
    }),
    http.post("/api/document", async ({ request }) => {
      const next: unknown = await request.json();
      document = {
        ...document,
        status:
          typeof next === "object" && next !== null && "status" in next && next.status === "allowed"
            ? "allowed"
            : "denied",
      };
      return HttpResponse.json(document);
    }),
    http.delete("/api/document", () => HttpResponse.json({})),
  ];
}
