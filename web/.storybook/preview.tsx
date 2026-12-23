import type { Preview } from "@storybook/react";
import { ThemeProvider, DensityProvider } from "@alexgorbatchev/shadcn";
import { mswLoader } from "msw-storybook-addon/csf3";
import "../style.css";
const preview: Preview = {
  loaders: [mswLoader()],
  decorators: [
    (Story) => (
      <ThemeProvider preset="shadcn" defaultTheme="dark">
        <DensityProvider density="comfortable" touchOnMobile>
          <Story />
        </DensityProvider>
      </ThemeProvider>
    ),
  ],
};
export default preview;
