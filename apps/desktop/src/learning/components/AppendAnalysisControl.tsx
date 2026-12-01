import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, Plus } from "lucide-react";

import { useDismissibleLayer } from "../../shared/hooks/use-dismissible-layer";
import { useDropdownMenuMotion } from "../../shared/hooks/use-dropdown-menu-motion";
import {
  availableAnalysisSections,
  type AnalysisFormatLabels,
  type AnalysisSectionKey,
} from "../analysis-format";
import type { LearningAnalysis, LearningTaskType } from "../types";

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

export function AppendAnalysisControl({
  analysis,
  disabled,
  onAppend,
}: {
  analysis: LearningAnalysis;
  disabled: boolean;
  onAppend: (target: "back" | "front", sections: AnalysisSectionKey[]) => void;
}) {
  const { t } = useTranslation();
  const available = useMemo(() => availableAnalysisSections(analysis), [analysis]);
  const [selected, setSelected] = useState<AnalysisSectionKey[]>(available);
  const [open, setOpen] = useState(false);
  const containerRef = useRef<HTMLDivElement>(null);
  const { menuRef, mounted } = useDropdownMenuMotion(open);
  useDismissibleLayer(open, containerRef, () => setOpen(false));

  useEffect(() => {
    setSelected(available);
  }, [available]);

  if (!available.length) return null;

  const labels = analysisFormatLabels(t, analysis.task_type);
  const sectionLabel = (key: AnalysisSectionKey): string => ({
    sentenceTranslation: labels.sentenceTranslation,
    meaning: labels.meaning,
    summary: labels.summary,
    facts: labels.facts,
    segments: labels.segments,
    grammar: labels.grammar,
    memoryTip: labels.memoryTip,
    examples: labels.examples,
  })[key];

  const toggle = (key: AnalysisSectionKey) => {
    setSelected((current) =>
      current.includes(key) ? current.filter((item) => item !== key) : [...current, key],
    );
  };

  const trigger = (target: "back" | "front", sections: AnalysisSectionKey[]) => {
    setOpen(false);
    onAppend(target, sections);
  };

  return (
    <div
      className="learning-split-button"
      ref={containerRef}
      onKeyDown={(event) => {
        if (event.key === "Escape") setOpen(false);
      }}
    >
      <button
        className="secondary-button learning-split-primary"
        type="button"
        disabled={disabled}
        onClick={() => trigger("back", available)}
      >
        <Plus size={14} aria-hidden="true" />
        {t("learning.card.appendAnalysisBack")}
      </button>
      <button
        className="secondary-button learning-split-toggle"
        type="button"
        disabled={disabled}
        aria-label={t("learning.card.appendAnalysisMenu")}
        aria-expanded={open}
        onClick={() => setOpen((current) => !current)}
      >
        <ChevronDown size={14} aria-hidden="true" />
      </button>
      {mounted && (
        <div
          className="dropdown-menu learning-append-menu"
          ref={menuRef}
          role="group"
          aria-label={t("learning.card.appendAnalysisMenu")}
          aria-hidden={!open}
          inert={!open}
        >
          <div className="learning-append-checks">
            {available.map((key) => (
              <label key={key} className="learning-append-check">
                <input
                  type="checkbox"
                  checked={selected.includes(key)}
                  onChange={() => toggle(key)}
                />
                <span>{sectionLabel(key)}</span>
              </label>
            ))}
          </div>
          <div className="learning-append-actions">
            <button
              className="dropdown-option"
              type="button"
              disabled={!selected.length}
              onClick={() => trigger("back", selected)}
            >
              {t("learning.card.appendAnalysisBack")}
            </button>
            <button
              className="dropdown-option"
              type="button"
              disabled={!selected.length}
              onClick={() => trigger("front", selected)}
            >
              {t("learning.card.appendAnalysisFront")}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
