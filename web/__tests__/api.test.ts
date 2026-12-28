import { expect, test } from "bun:test";
import { readDirectories, readDocument } from "../api";
test("reads a configuration reply", () => {
  expect(readDocument({ dir: "/project", content: "@daily echo ok", revision: "r1", status: "allowed" })).toEqual({
    dir: "/project",
    content: "@daily echo ok",
    revision: "r1",
    status: "allowed",
  });
});
test.each([[null], [{}], [{ dir: "/project", content: 1 }], [[]]])("rejects malformed document %j", (value) => {
  expect(() => readDocument(value)).toThrow("invalid configuration");
});
test("accepts an empty store reply", () => {
  expect(readDirectories(null)).toEqual([]);
});
test("reads tracked directories", () => {
  expect(readDirectories([{ dir: "/project" }])).toEqual([{ dir: "/project" }]);
});
test.each([{}, "bad"])("rejects malformed lists", (value) => {
  expect(() => readDirectories(value)).toThrow("invalid directory list");
});
test("rejects malformed directory entries", () => {
  expect(() => readDirectories([{}])).toThrow("invalid directory.");
});
