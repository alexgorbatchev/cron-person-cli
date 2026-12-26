import type { Preview } from "@storybook/react";
import { ThemeProvider, DensityProvider } from "@alexgorbatchev/shadcn";
import { assertIconAlignment } from "@alexgorbatchev/shadcn/testing";
import { mswLoader } from "msw-storybook-addon/csf3";
import "../style.css";
const preview: Preview = {
  // Every icon stands on the first line of its text, within 1px.
  afterEach: ({ canvasElement }) => assertIconAlignment(canvasElement.ownerDocument.body),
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
