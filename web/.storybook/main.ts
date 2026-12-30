import { defineStorybookConfig } from "@alexgorbatchev/bun-browser-test/storybook";

export default defineStorybookConfig({
  stories: ["../components/stories/**/*.stories.tsx"],
  staticDirs: ["../public"],
});
