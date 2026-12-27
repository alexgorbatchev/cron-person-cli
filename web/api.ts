export interface IDirectory {
  dir: string;
}
export interface IDocument extends IDirectory {
  content: string;
  revision: string;
  status: string;
}
export async function request(path: string, method = "GET", body?: IDocument): Promise<unknown> {
  const options: RequestInit = {
    method,
    headers: { "X-Dashboard-Token": window.location.hash.slice(1), "Content-Type": "application/json" },
  };
  if (body) options.body = JSON.stringify(body);
  const response = await fetch(`/api/${path}`, options);
  if (!response.ok) throw new Error(await response.text());
  return response.json();
}
export function readDocument(value: unknown): IDocument {
  if (
    typeof value === "object" &&
    value !== null &&
    "dir" in value &&
    typeof value.dir === "string" &&
    "content" in value &&
    typeof value.content === "string" &&
    "revision" in value &&
    typeof value.revision === "string" &&
    "status" in value &&
    typeof value.status === "string"
  )
    return { dir: value.dir, content: value.content, revision: value.revision, status: value.status };
  throw new Error("The dashboard returned an invalid configuration.");
}
export function readDirectories(value: unknown): IDirectory[] {
  if (value === null) return [];
  if (!Array.isArray(value)) throw new Error("The dashboard returned an invalid directory list.");
  return value.map((item: unknown) => {
    if (typeof item === "object" && item !== null && "dir" in item && typeof item.dir === "string")
      return { dir: item.dir };
    throw new Error("The dashboard returned an invalid directory.");
  });
}
