import type { Subtitle } from "./runtime";

export type LookupAnchor = {
  top: number;
  bottom: number;
  centerX: number;
  left?: number;
  right?: number;
};

export interface DictionaryEntry {
  term: string;
  language: string;
  definition: string;
  reading?: string | null;
  dictionary?: string | null;
}

export type Page = "live" | "learning" | "automation" | "settings";

export type LookupOrigin = {
  id: number | null;
  language: string | null;
  source: Subtitle["source"] | null;
  createdAt: string;
  translation: string | null;
  translationLanguage?: string | null;
};

export type SelectionTarget = {
  selectedText: string;
  context: string;
  origin?: LookupOrigin;
  anchor: LookupAnchor;
  inScrollRegion?: boolean;
  range?: Range;
};

export type Lookup = SelectionTarget & {
  term: string;
  entries: DictionaryEntry[];
};
