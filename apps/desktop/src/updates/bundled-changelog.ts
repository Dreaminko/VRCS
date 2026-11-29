import bundledChangelogMarkdown from "../../../../docs/CHANGELOG.md?raw";

import { parseChangelogDocument, type ChangelogVersionEntry } from "./update-notes";

export const BUNDLED_CHANGELOG_ENTRIES: readonly ChangelogVersionEntry[] =
  parseChangelogDocument(bundledChangelogMarkdown);
