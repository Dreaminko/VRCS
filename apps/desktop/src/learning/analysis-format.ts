import type {
  CardTemplateBaseType,
  CardTemplateBlock,
  CardTemplateLayout,
  CardTemplateMap,
  CustomCardTemplate,
  LearningAnalysis,
  LearningCardDraft,
  LearningCardType,
  LearningTaskType,
} from "./types.ts";

export const CARD_TERM_MAX_LENGTH = 5_000;
export const CARD_DEFINITION_MAX_LENGTH = 20_000;
export const MAX_CUSTOM_CARD_TEMPLATES = 20;

export const BUILTIN_CARD_TYPES: readonly LearningCardType[] = [
  "vocabulary",
  "sentence",
  "word_for_word_breakdown",
  "fill_blank",
];

export const BASE_CARD_TEMPLATE_BLOCKS: readonly CardTemplateBlock[] = [
  "reading",
  "meaning",
  "source_sentence",
];

export const AI_CARD_TEMPLATE_BLOCKS: readonly CardTemplateBlock[] = [
  "sentence_translation",
  "contextual_meaning",
  "summary",
  "word_facts",
  "segments",
  "grammar_points",
  "memory_tip",
  "examples",
];

export const ALL_CARD_TEMPLATE_BLOCKS: readonly CardTemplateBlock[] = [
  ...BASE_CARD_TEMPLATE_BLOCKS,
  ...AI_CARD_TEMPLATE_BLOCKS,
];

export const DEFAULT_CARD_TEMPLATES: CardTemplateMap = {
  vocabulary: { front: ["reading"], back: ["meaning", "source_sentence"] },
  sentence: { front: [], back: ["meaning"] },
  word_for_word_breakdown: {
    front: [],
    back: ["source_sentence", "sentence_translation", "segments", "grammar_points"],
  },
  fill_blank: { front: ["reading"], back: ["meaning", "source_sentence"] },
};

export type AnalysisSectionKey =
  | "sentenceTranslation"
  | "meaning"
  | "summary"
  | "facts"
  | "segments"
  | "grammar"
  | "memoryTip"
  | "examples";

const BLOCK_TO_ANALYSIS_SECTION: Partial<Record<CardTemplateBlock, AnalysisSectionKey>> = {
  sentence_translation: "sentenceTranslation",
  contextual_meaning: "meaning",
  summary: "summary",
  word_facts: "facts",
  segments: "segments",
  grammar_points: "grammar",
  memory_tip: "memoryTip",
  examples: "examples",
};

export interface AnalysisFormatLabels {
  sentenceTranslation: string;
  meaning: string;
  summary: string;
  facts: string;
  reading: string;
  baseForm: string;
  partOfSpeech: string;
  register: string;
  segments: string;
  grammar: string;
  memoryTip: string;
  examples: string;
}

export function cloneCardTemplateMap(source: CardTemplateMap = DEFAULT_CARD_TEMPLATES): CardTemplateMap {
  return {
    vocabulary: { front: [...source.vocabulary.front], back: [...source.vocabulary.back] },
    sentence: { front: [...source.sentence.front], back: [...source.sentence.back] },
    word_for_word_breakdown: {
      front: [...source.word_for_word_breakdown.front],
      back: [...source.word_for_word_breakdown.back],
    },
    fill_blank: { front: [...source.fill_blank.front], back: [...source.fill_blank.back] },
  };
}

export function normalizeCardTemplateLayout(
  raw: unknown,
  fallback: CardTemplateLayout = { front: [], back: [] },
): CardTemplateLayout {
  if (!raw || typeof raw !== "object") {
    return { front: [...fallback.front], back: [...fallback.back] };
  }
  const value = raw as { front?: unknown; back?: unknown };
  const seen = new Set<CardTemplateBlock>();
  const collect = (items: unknown): CardTemplateBlock[] => {
    if (!Array.isArray(items)) return [];
    const result: CardTemplateBlock[] = [];
    for (const item of items) {
      if (typeof item === "string" && ALL_CARD_TEMPLATE_BLOCKS.includes(item as CardTemplateBlock)) {
        const block = item as CardTemplateBlock;
        if (!seen.has(block)) {
          seen.add(block);
          result.push(block);
        }
      }
    }
    return result;
  };
  return {
    front: Array.isArray(value.front) ? collect(value.front) : collect(fallback.front),
    back: Array.isArray(value.back) ? collect(value.back) : collect(fallback.back),
  };
}

export function normalizeCustomCardTemplates(raw: unknown): CustomCardTemplate[] {
  if (!Array.isArray(raw)) return [];
  const seen = new Set<string>();
  const result: CustomCardTemplate[] = [];
  for (const entry of raw) {
    if (!entry || typeof entry !== "object") continue;
    const candidate = entry as Partial<CustomCardTemplate>;
    const id = typeof candidate.id === "string" ? candidate.id.trim() : "";
    const name = typeof candidate.name === "string" ? candidate.name.trim().slice(0, 40) : "";
    const baseType = candidate.baseType;
    if (
      !id
      || id.length > 64
      || !/^[a-zA-Z0-9_-]+$/.test(id)
      || seen.has(id)
      || !name
      || (baseType !== "vocabulary" && baseType !== "sentence" && baseType !== "fill_blank")
    ) {
      continue;
    }
    seen.add(id);
    const layout = normalizeCardTemplateLayout(candidate);
    result.push({ id, name, baseType, front: layout.front, back: layout.back });
    if (result.length >= MAX_CUSTOM_CARD_TEMPLATES) break;
  }
  return result;
}

export function moveTemplateBlock(
  layout: CardTemplateLayout,
  block: CardTemplateBlock,
  targetZone: "front" | "back" | "pool",
  targetIndex?: number,
): CardTemplateLayout {
  const front = layout.front.filter((item) => item !== block);
  const back = layout.back.filter((item) => item !== block);
  if (targetZone === "pool") return { front, back };
  const target = targetZone === "front" ? front : back;
  const clamped = targetIndex === undefined
    ? target.length
    : Math.max(0, Math.min(target.length, targetIndex));
  target.splice(clamped, 0, block);
  return { front, back };
}

export function unusedTemplateBlocks(layout: CardTemplateLayout): CardTemplateBlock[] {
  const used = new Set<CardTemplateBlock>([...layout.front, ...layout.back]);
  return ALL_CARD_TEMPLATE_BLOCKS.filter((block) => !used.has(block));
}

export function templateSelectionKey(
  cardType: LearningCardType,
  templateId?: string | null,
  customTemplates: readonly CustomCardTemplate[] = [],
): string {
  if (templateId && customTemplates.some((template) => template.id === templateId)) {
    return `custom:${templateId}`;
  }
  return cardType;
}

export function resolveCardTemplateSelection(
  selectionKey: string,
  cardTemplates: CardTemplateMap,
  customTemplates: readonly CustomCardTemplate[],
): {
  selectionKey: string;
  cardType: LearningCardType;
  baseType: CardTemplateBaseType | "word_for_word_breakdown";
  templateId: string | null;
  layout: CardTemplateLayout;
  custom?: CustomCardTemplate;
} {
  if (selectionKey.startsWith("custom:")) {
    const id = selectionKey.slice("custom:".length);
    const custom = customTemplates.find((item) => item.id === id);
    if (custom) {
      return {
        selectionKey,
        cardType: custom.baseType,
        baseType: custom.baseType,
        templateId: custom.id,
        layout: { front: custom.front, back: custom.back },
        custom,
      };
    }
  }
  const cardType = BUILTIN_CARD_TYPES.includes(selectionKey as LearningCardType)
    ? (selectionKey as LearningCardType)
    : "sentence";
  return {
    selectionKey: cardType,
    cardType,
    baseType: cardType,
    templateId: null,
    layout: cardTemplates[cardType] ?? DEFAULT_CARD_TEMPLATES[cardType],
  };
}

export function availableAnalysisSections(analysis: LearningAnalysis): AnalysisSectionKey[] {
  const sections: AnalysisSectionKey[] = [];
  if (analysis.sentence_translation?.trim()) sections.push("sentenceTranslation");
  if (analysis.current_meaning?.trim()) sections.push("meaning");
  if (analysis.summary?.trim()) sections.push("summary");
  if (factEntries(analysis).length > 0) sections.push("facts");
  if (analysis.segments.some((s) => s.text.trim() || s.explanation.trim())) sections.push("segments");
  if (analysis.grammar_points.some((p) => p.form.trim() || p.meaning.trim() || p.note.trim())) sections.push("grammar");
  if (analysis.memory_tip?.trim()) sections.push("memoryTip");
  if (analysis.examples.some((e) => e.source.trim() || e.translation.trim())) sections.push("examples");
  return sections;
}

export function formatAnalysisSection(
  analysis: LearningAnalysis,
  labels: AnalysisFormatLabels,
  section: AnalysisSectionKey,
): string {
  switch (section) {
    case "sentenceTranslation":
      return analysis.sentence_translation?.trim()
        ? `【${labels.sentenceTranslation}】\n${analysis.sentence_translation.trim()}`
        : "";
    case "meaning":
      return analysis.current_meaning?.trim()
        ? `【${labels.meaning}】\n${analysis.current_meaning.trim()}`
        : "";
    case "summary":
      return analysis.summary?.trim()
        ? `【${labels.summary}】\n${analysis.summary.trim()}`
        : "";
    case "facts": {
      const facts = factEntries(analysis, labels);
      return facts.length > 0
        ? `【${labels.facts}】\n${facts.map(([k, v]) => `- ${k}：${v}`).join("\n")}`
        : "";
    }
    case "segments": {
      const lines = analysis.segments
        .map((segment) => {
          const text = segment.text.trim();
          const explanation = segment.explanation.trim();
          if (!text && !explanation) return "";
          const reading = segment.reading?.trim() ? ` (${segment.reading.trim()})` : "";
          const role = segment.role.trim() ? ` [${segment.role.trim()}]` : "";
          const head = `${text}${reading}${role}`;
          return explanation ? `- ${head}：${explanation}` : `- ${head}`;
        })
        .filter(Boolean);
      return lines.length > 0 ? `【${labels.segments}】\n${lines.join("\n")}` : "";
    }
    case "grammar": {
      const lines = analysis.grammar_points
        .map((point) => {
          const form = point.form.trim();
          const meaning = point.meaning.trim();
          const note = point.note.trim();
          if (!form && !meaning && !note) return "";
          let line = form && meaning ? `- ${form}：${meaning}` : `- ${form || meaning}`;
          if (note) line += ` — ${note}`;
          return line;
        })
        .filter(Boolean);
      return lines.length > 0 ? `【${labels.grammar}】\n${lines.join("\n")}` : "";
    }
    case "memoryTip":
      return analysis.memory_tip?.trim()
        ? `【${labels.memoryTip}】\n${analysis.memory_tip.trim()}`
        : "";
    case "examples": {
      const lines = analysis.examples
        .map((example) => {
          const source = example.source.trim();
          const translation = example.translation.trim();
          if (!source && !translation) return "";
          return source && translation ? `- ${source} — ${translation}` : `- ${source || translation}`;
        })
        .filter(Boolean);
      return lines.length > 0 ? `【${labels.examples}】\n${lines.join("\n")}` : "";
    }
  }
}

export function formatAnalysisForCard(
  analysis: LearningAnalysis,
  labels: AnalysisFormatLabels,
  selectedSections?: readonly AnalysisSectionKey[],
): string {
  const order = selectedSections ?? availableAnalysisSections(analysis);
  const seen = new Set<AnalysisSectionKey>();
  const blocks: string[] = [];
  for (const section of order) {
    if (seen.has(section)) continue;
    seen.add(section);
    const formatted = formatAnalysisSection(analysis, labels, section);
    if (formatted) blocks.push(formatted);
  }
  return blocks.join("\n\n");
}

export function appendAnalysisToDraft(
  draft: LearningCardDraft,
  target: "back" | "front",
  formattedText: string,
): { draft: LearningCardDraft; appended: boolean; duplicate: boolean; truncated: boolean } {
  const addition = formattedText.trim();
  if (!addition) {
    return { draft, appended: false, duplicate: false, truncated: false };
  }
  const field = target === "front" ? "term" : "definition";
  const maxLength = target === "front" ? CARD_TERM_MAX_LENGTH : CARD_DEFINITION_MAX_LENGTH;
  const current = draft[field].trim();
  if (current && current.includes(addition)) {
    return { draft, appended: false, duplicate: true, truncated: false };
  }
  const combined = current ? `${current}\n\n${addition}` : addition;
  const truncated = combined.length > maxLength;
  const nextValue = truncated ? `${combined.slice(0, maxLength - 1)}…` : combined;
  return {
    draft: { ...draft, [field]: nextValue },
    appended: true,
    duplicate: false,
    truncated,
  };
}

export function applyAnalysisLayoutToDraft(
  draft: LearningCardDraft,
  analysis: LearningAnalysis,
  labels: AnalysisFormatLabels,
  layout: CardTemplateLayout,
): {
  draft: LearningCardDraft;
  appendedFront: boolean;
  appendedBack: boolean;
  duplicate: boolean;
  truncated: boolean;
} {
  const mapSections = (blocks: readonly CardTemplateBlock[]) => blocks
    .map((block) => BLOCK_TO_ANALYSIS_SECTION[block])
    .filter((section): section is AnalysisSectionKey => Boolean(section));
  const configuredFront = mapSections(layout.front);
  let configuredBack = mapSections(layout.back);
  if (configuredFront.length === 0 && configuredBack.length === 0) {
    configuredBack = availableAnalysisSections(analysis);
  }

  let nextDraft = draft;
  let appendedFront = false;
  let appendedBack = false;
  let sawDuplicate = false;
  let sawTruncated = false;

  const appendSide = (target: "front" | "back", sections: readonly AnalysisSectionKey[]) => {
    for (const section of sections) {
      const formatted = formatAnalysisSection(analysis, labels, section);
      if (!formatted) continue;
      const result = appendAnalysisToDraft(nextDraft, target, formatted);
      if (result.duplicate) sawDuplicate = true;
      if (result.truncated) sawTruncated = true;
      if (result.appended) {
        nextDraft = result.draft;
        if (target === "front") appendedFront = true;
        else appendedBack = true;
      }
    }
  };

  appendSide("front", configuredFront);
  appendSide("back", configuredBack);

  return {
    draft: nextDraft,
    appendedFront,
    appendedBack,
    duplicate: !appendedFront && !appendedBack && sawDuplicate,
    truncated: sawTruncated,
  };
}

export function analysisFormatLabels(
  t: (key: string) => string,
  taskType?: LearningTaskType,
): AnalysisFormatLabels {
  const isBreakdown = taskType === "word_for_word_breakdown";
  return {
    sentenceTranslation: t("learning.analysis.sentenceTranslation"),
    meaning: t("learning.analysis.currentMeaning"),
    summary: t("learning.analysis.summary"),
    facts: t("learning.analysis.details"),
    reading: t("learning.card.reading"),
    baseForm: t("learning.analysis.baseForm"),
    partOfSpeech: t("learning.analysis.partOfSpeech"),
    register: t("learning.analysis.register"),
    segments: t(isBreakdown ? "learning.analysis.wordBreakdown" : "learning.analysis.segments"),
    grammar: t(isBreakdown ? "learning.analysis.grammarSuffixNotes" : "learning.analysis.grammarPoints"),
    memoryTip: t("learning.analysis.memoryTip"),
    examples: t("learning.analysis.examples"),
  };
}

export function cardBlockLabels(
  t: (key: string) => string,
): Record<CardTemplateBlock, string> {
  return {
    reading: t("learning.card.blocks.reading"),
    meaning: t("learning.card.blocks.meaning"),
    source_sentence: t("learning.card.blocks.source_sentence"),
    sentence_translation: t("learning.card.blocks.sentence_translation"),
    contextual_meaning: t("learning.card.blocks.contextual_meaning"),
    summary: t("learning.card.blocks.summary"),
    word_facts: t("learning.card.blocks.word_facts"),
    segments: t("learning.card.blocks.segments"),
    grammar_points: t("learning.card.blocks.grammar_points"),
    memory_tip: t("learning.card.blocks.memory_tip"),
    examples: t("learning.card.blocks.examples"),
  };
}

function factEntries(analysis: LearningAnalysis, labels?: AnalysisFormatLabels): [string, string][] {
  return [
    [labels?.reading ?? "reading", analysis.reading?.trim()],
    [labels?.baseForm ?? "baseForm", analysis.base_form?.trim()],
    [labels?.partOfSpeech ?? "partOfSpeech", analysis.part_of_speech?.trim()],
    [labels?.register ?? "register", analysis.register?.trim()],
  ].filter((entry): entry is [string, string] => Boolean(entry[1]));
}
