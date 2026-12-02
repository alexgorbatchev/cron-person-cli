import type { StorybookConfig } from "@storybook/react-vite";
import tailwind from "@tailwindcss/vite";
const config: StorybookConfig = {
  stories: ["../components/stories/**/*.stories.tsx"],
  framework: "@storybook/react-vite",
  addons: ["@storybook/addon-vitest"],
  staticDirs: ["../public"],
  viteFinal: (config) => ({
    ...config,
    plugins: [...(config.plugins ?? []), tailwind()],
    optimizeDeps: {
      ...config.optimizeDeps,
      include: [...(config.optimizeDeps?.include ?? []), "msw-storybook-addon/csf3"],
    },
  }),
};
export default config;
