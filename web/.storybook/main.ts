import { pluginReact } from "@rsbuild/plugin-react";
import tailwind from "@tailwindcss/postcss";
import type { StorybookConfig } from "storybook-react-rsbuild";

const config: StorybookConfig = {
  stories: ["../components/stories/**/*.stories.tsx"],
  framework: "storybook-react-rsbuild",
  staticDirs: ["../public"],
  rsbuildFinal: (rsbuildConfig) => ({
    ...rsbuildConfig,
    plugins: [...(rsbuildConfig.plugins ?? []), pluginReact()],
    tools: {
      ...rsbuildConfig.tools,
      postcss: {
        postcssOptions: {
          plugins: [tailwind()],
        },
      },
    },
  }),
};

export default config;
