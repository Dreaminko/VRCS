import { useTranslation } from "react-i18next";
import { ChevronDown } from "lucide-react";

import { RubyText } from "../../ruby/RubyText";
import type { LearningAnalysis, PartialLearningAnalysis } from "../types";

export function LearningAnalysisView({
  analysis,
  streaming = false,
  showHeading = true,
  showDetails = true,
  showTranslation = true,
}: {
  analysis: LearningAnalysis | PartialLearningAnalysis;
  streaming?: boolean;
  showHeading?: boolean;
  showDetails?: boolean;
  showTranslation?: boolean;
}) {
  const { t } = useTranslation();
  const facts = [
    [t("learning.card.reading"), analysis.reading],
    [t("learning.analysis.baseForm"), analysis.base_form],
    [t("learning.analysis.partOfSpeech"), analysis.part_of_speech],
    [t("learning.analysis.register"), analysis.register],
  ].filter((entry): entry is [string, string] => Boolean(entry[1]));
  const segments = (analysis.segments ?? []).filter((segment) => segment.text || segment.role || segment.explanation);
  const grammarPoints = (analysis.grammar_points ?? []).filter((point) => point.form || point.meaning || point.note);
  const examples = (analysis.examples ?? []).filter((example) => example.source || example.translation);
  const customBlocks = (analysis.custom_blocks ?? []).filter((block) => block.content?.trim());
  const uncertainties = (analysis.uncertainties ?? []).filter(Boolean);
  const isBreakdown = analysis.task_type === "word_for_word_breakdown";

  return (
    <section className="learning-analysis" aria-label={t("learning.analysis.title")}>
      {showHeading && (
        <div className="learning-section-heading">
          <h3>{t("learning.analysis.title")}</h3>
        </div>
      )}
      {showTranslation && analysis.sentence_translation && <div className="learning-analysis-summary learning-analysis-meaning">
        <h4>{t("learning.analysis.sentenceTranslation")}</h4>
        <p>{analysis.sentence_translation}</p>
      </div>}
      {analysis.current_meaning && <div className="learning-analysis-summary learning-analysis-meaning">
        <h4>{t("learning.analysis.currentMeaning")}</h4>
        <p>{analysis.current_meaning}</p>
      </div>}
      {analysis.summary && <div className="learning-analysis-summary">
        <h4>{t("learning.analysis.summary")}</h4>
        <p>{analysis.summary}</p>
      </div>}
      {facts.length > 0 && (
        <dl className="learning-analysis-facts">
          {facts.map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}
        </dl>
      )}
      {segments.length > 0 && (
        <section className="learning-analysis-block">
          <h4>{t(isBreakdown ? "learning.analysis.wordBreakdown" : "learning.analysis.segments")}</h4>
          <ol className="learning-analysis-segments">
            {segments.map((segment, index) => <li key={index}>
              <div className="learning-analysis-term">
                {segment.text && <strong>{segment.text}</strong>}
                {segment.reading && <span className="learning-analysis-reading">{segment.reading}</span>}
                {segment.role && <span>{segment.role}</span>}
              </div>
              {segment.explanation && <p>{segment.explanation}</p>}
            </li>)}
          </ol>
        </section>
      )}
      {grammarPoints.length > 0 && (
        <section className="learning-analysis-block">
          <h4>{t(isBreakdown ? "learning.analysis.grammarSuffixNotes" : "learning.analysis.grammarPoints")}</h4>
          <ul className="learning-analysis-entries">
            {grammarPoints.map((point, index) => <li key={index}>
              {point.form && <strong>{point.form}</strong>}
              {point.meaning && <p>{point.meaning}</p>}
              {point.note && <p className="learning-analysis-note">{point.note}</p>}
            </li>)}
          </ul>
        </section>
      )}
      {analysis.memory_tip && (
        <section className="learning-analysis-block learning-analysis-tip">
          <h4>{t("learning.analysis.memoryTip")}</h4>
          <p>{analysis.memory_tip}</p>
        </section>
      )}
      {examples.length > 0 && (
        <section className="learning-analysis-block">
          <h4>{t("learning.analysis.examples")}</h4>
          <ul className="learning-analysis-entries learning-analysis-examples">
            {examples.map((example, index) => <li key={index}>
              {example.source && <p className="learning-reading-text"><RubyText text={example.source} /></p>}
              {example.translation && <p className="learning-analysis-note">{example.translation}</p>}
            </li>)}
          </ul>
        </section>
      )}
      {customBlocks.map((block, blockIndex) => {
        const lines = (block.content ?? "").split(/\r?\n/).map((line) => line.trim()).filter(Boolean);
        const isBulleted = lines.length > 0 && lines.every((line) => /^(?:[-*]|•)\s+/.test(line));
        return (
          <section key={block.id || blockIndex} className="learning-analysis-block">
            <h4>{block.title || block.id}</h4>
            {isBulleted ? (
              <ul>{lines.map((line, index) => <li key={index}>{line.replace(/^(?:[-*]|•)\s+/, "")}</li>)}</ul>
            ) : (
              <p>{(block.content ?? "").trim()}</p>
            )}
          </section>
        );
      })}
      {uncertainties.length > 0 && (
        <section className="learning-analysis-block learning-analysis-caveats">
          <h4>{t("learning.analysis.uncertainties")}</h4>
          <ul>{uncertainties.map((value, index) => <li key={index}>{value}</li>)}</ul>
        </section>
      )}
      {showDetails && !streaming && "confidence" in analysis && (
        <details className="learning-disclosure">
          <summary>{t("learning.analysis.details")}<ChevronDown size={15} aria-hidden="true" /></summary>
          <div className="learning-disclosure-body">
            <p className="learning-analysis-meta">{analysis.provider} · {analysis.model}</p>
            <p className="learning-analysis-meta">{t("learning.analysis.confidence", { value: String(analysis.confidence) })}</p>
            <p className="learning-analysis-meta">{t("learning.analysis.metadata", { task: analysis.task_type, prompt: analysis.prompt_version })}</p>
          </div>
        </details>
      )}
    </section>
  );
}
