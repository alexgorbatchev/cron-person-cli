import createOxfmtConfig from "@alexgorbatchev/typescript-ai-policy/oxfmt-config";
import glossaryTool from "./glossary/tool.json";

// The glossary's own tool is updated from its template and must stay as installed. The rest is generated.
const glossaryFiles = [...Object.keys(glossaryTool), "tool.json", "seen.json", "site/screens.js"];
export default createOxfmtConfig(() => ({ ignorePatterns: glossaryFiles.map((name) => `glossary/${name}`) }));
