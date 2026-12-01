import type { LearningAnalysis, LearningCardDraft } from "./types.ts";

export const CARD_TERM_MAX_LENGTH = 5_000;
export const CARD_DEFINITION_MAX_LENGTH = 20_000;

export type AnalysisSectionKey =
  | "sentenceTranslation"
  | "meaning"
  | "summary"
  | "facts"
  | "segments"
  | "grammar"
  | "memoryTip"
  | "examples";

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

export function formatAnalysisForCard(
  analysis: LearningAnalysis,
  labels: AnalysisFormatLabels,
  selectedSections?: readonly AnalysisSectionKey[],
): string {
  const allowed = new Set(selectedSections ?? availableAnalysisSections(analysis));
  const blocks: string[] = [];

  if (allowed.has("sentenceTranslation") && analysis.sentence_translation?.trim()) {
    blocks.push(`【${labels.sentenceTranslation}】\n${analysis.sentence_translation.trim()}`);
  }
  if (allowed.has("meaning") && analysis.current_meaning?.trim()) {
    blocks.push(`【${labels.meaning}】\n${analysis.current_meaning.trim()}`);
  }
  if (allowed.has("summary") && analysis.summary?.trim()) {
    blocks.push(`【${labels.summary}】\n${analysis.summary.trim()}`);
  }
  if (allowed.has("facts")) {
    const facts = factEntries(analysis, labels);
    if (facts.length > 0) {
      blocks.push(`【${labels.facts}】\n${facts.map(([k, v]) => `- ${k}：${v}`).join("\n")}`);
    }
  }
  if (allowed.has("segments")) {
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
    if (lines.length > 0) blocks.push(`【${labels.segments}】\n${lines.join("\n")}`);
  }
  if (allowed.has("grammar")) {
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
    if (lines.length > 0) blocks.push(`【${labels.grammar}】\n${lines.join("\n")}`);
  }
  if (allowed.has("memoryTip") && analysis.memory_tip?.trim()) {
    blocks.push(`【${labels.memoryTip}】\n${analysis.memory_tip.trim()}`);
  }
  if (allowed.has("examples")) {
    const lines = analysis.examples
      .map((example) => {
        const source = example.source.trim();
        const translation = example.translation.trim();
        if (!source && !translation) return "";
        return source && translation ? `- ${source} — ${translation}` : `- ${source || translation}`;
      })
      .filter(Boolean);
    if (lines.length > 0) blocks.push(`【${labels.examples}】\n${lines.join("\n")}`);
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

function factEntries(analysis: LearningAnalysis, labels?: AnalysisFormatLabels): [string, string][] {
  return [
    [labels?.reading ?? "reading", analysis.reading?.trim()],
    [labels?.baseForm ?? "baseForm", analysis.base_form?.trim()],
    [labels?.partOfSpeech ?? "partOfSpeech", analysis.part_of_speech?.trim()],
    [labels?.register ?? "register", analysis.register?.trim()],
  ].filter((entry): entry is [string, string] => Boolean(entry[1]));
}
