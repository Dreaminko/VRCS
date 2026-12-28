import { useEffect, useMemo, useRef, useState, type RefObject, type UIEventHandler } from "react";
import { useTranslation } from "react-i18next";
import { Archive, ArrowLeft, ArrowLeftRight, BookOpenText, ChevronDown, CreditCard, Languages, MoreHorizontal, Pencil, RefreshCw, RotateCcw, Save, Sparkles, Trash2, TriangleAlert } from "lucide-react";

import { prefersReducedMotion } from "../../shared/app-motion";
import { isImeComposingEvent } from "../../shared/lib/ime";
import { Popconfirm } from "../../shared/ui/Popconfirm";
import { useDismissibleLayer } from "../../shared/hooks/use-dismissible-layer";
import { useDropdownMenuMotion } from "../../shared/hooks/use-dropdown-menu-motion";
import { DropdownField } from "../../shared/ui/DropdownField";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { RubyText } from "../../ruby/RubyText";
import { localizedLanguageName } from "../../translation/translation-languages";
import type { LearningWorkspaceController } from "../hooks/useLearningWorkspace";
import {
  buildLanguageDropdownOptions,
  buildSwapItemTextPatch,
  resolveLearningLanguages,
  swapLearningLanguages,
} from "../language-control";
import { hasPartialLearningAnalysisContent } from "../analysis-format";
import { learningTaskForKind } from "../learning";
import { learningItemEditor } from "../learning-edits";
import { useLearningItemEdits, useStreamingLearningAnalysis } from "../learning-store";
import type { LearningAnalysisFocus, LearningItem, LearningTaskType } from "../types";
import { LearningAnalysisView } from "./LearningAnalysisView";
import { LearningCardEditor, type AppendFeedback } from "./LearningCardEditor";

export function LearningItemDetail({
  item,
  workspace,
  ankiEnabled,
  ankiAvailable,
  view,
  onViewChange,
  onBack,
  onOpenAiSettings,
  onOpenCardTemplates,
  scrollRef,
  onScroll,
}: {
  item: LearningItem;
  workspace: LearningWorkspaceController;
  ankiEnabled: boolean;
  ankiAvailable: boolean;
  view: "study" | "card";
  onViewChange: (view: "study" | "card") => void;
  onBack: () => void;
  onOpenAiSettings: () => void;
  onOpenCardTemplates?: (templateKey?: string) => void;
  scrollRef: RefObject<HTMLDivElement | null>;
  onScroll: UIEventHandler<HTMLDivElement>;
}) {
  const { t, i18n } = useTranslation();
  const itemEdit = useLearningItemEdits(item.id);
  const { workingText, cardType, templateId, draft } = learningItemEditor(item, itemEdit);
  const [appendFeedback, setAppendFeedback] = useState<AppendFeedback | null>(null);
  const locale = i18n.resolvedLanguage ?? workspace.locale ?? "en-US";
  const languages = useMemo(() => resolveLearningLanguages({
    itemSourceLanguage: item.source_language,
    workingText,
    sourceText: item.source_text,
    preferences: workspace.preferences,
    itemOverride: itemEdit,
    uiLocale: locale,
  }), [item.source_language, item.source_text, itemEdit, locale, workingText, workspace.preferences]);
  const explainInOptions = useMemo(() => buildLanguageDropdownOptions(
    workspace.preferences.explainInLanguages ?? [],
    languages.explainInLanguage,
    locale,
    { temporaryDescription: t("learning.ai.temporaryLanguage") },
  ), [languages.explainInLanguage, locale, t, workspace.preferences.explainInLanguages]);
  const speakingOptions = useMemo(() => buildLanguageDropdownOptions(
    workspace.preferences.speakingLanguages ?? [],
    languages.speakingValue,
    locale,
    {
      autoLabel: t("learning.ai.autoSpeaking"),
      autoDetectedCode: languages.detectedSourceLanguage,
      formatAutoDetected: (language) => t("learning.ai.autoDetectedSpeaking", { language }),
      temporaryDescription: t("learning.ai.temporaryLanguage"),
    },
  ), [languages.detectedSourceLanguage, languages.speakingValue, locale, t, workspace.preferences.speakingLanguages]);
  const swapTooltip = languages.canSwap && languages.effectiveSpeakingLanguage
    ? t("learning.ai.swapLanguagesTooltip", {
      speaking: localizedLanguageName(languages.effectiveSpeakingLanguage, locale),
      explainIn: localizedLanguageName(languages.explainInLanguage, locale),
    })
    : t("learning.ai.swapUnavailable");
  const speakingFieldRef = useRef<HTMLDivElement>(null);
  const explainInFieldRef = useRef<HTMLDivElement>(null);
  const swapButtonRef = useRef<HTMLButtonElement>(null);
  const swapAnimationsRef = useRef<Animation[]>([]);

  useEffect(() => () => {
    for (const animation of swapAnimationsRef.current) animation.cancel();
    swapAnimationsRef.current = [];
  }, []);

  const handleSwapLanguages = () => {
    const swapped = swapLearningLanguages(languages.effectiveSpeakingLanguage, languages.explainInLanguage);
    if (!swapped) return;
    workspace.editItem(item.id, swapped);
    if (prefersReducedMotion()) return;
    for (const animation of swapAnimationsRef.current) animation.cancel();
    const nextAnimations: Animation[] = [];
    const animateElement = (
      element: Element | null | undefined,
      keyframes: Keyframe[],
      duration: number,
      easing: string,
    ) => {
      const animation = element?.animate?.(keyframes, { duration, easing });
      if (animation) nextAnimations.push(animation);
    };
    animateElement(
      swapButtonRef.current?.querySelector("svg"),
      [{ transform: "rotate(0deg)" }, { transform: "rotate(180deg)" }],
      240,
      "cubic-bezier(0.22, 1, 0.36, 1)",
    );
    animateElement(
      speakingFieldRef.current?.querySelector(".dropdown-value"),
      [{ opacity: 0, transform: "translateX(12px)" }, { opacity: 1, transform: "translateX(0)" }],
      220,
      "cubic-bezier(0.16, 1, 0.3, 1)",
    );
    animateElement(
      speakingFieldRef.current?.querySelector(".dropdown-trigger"),
      [{ transform: "translateX(4px)" }, { transform: "translateX(0)" }],
      220,
      "cubic-bezier(0.16, 1, 0.3, 1)",
    );
    animateElement(
      explainInFieldRef.current?.querySelector(".dropdown-value"),
      [{ opacity: 0, transform: "translateX(-12px)" }, { opacity: 1, transform: "translateX(0)" }],
      220,
      "cubic-bezier(0.16, 1, 0.3, 1)",
    );
    animateElement(
      explainInFieldRef.current?.querySelector(".dropdown-trigger"),
      [{ transform: "translateX(-4px)" }, { transform: "translateX(0)" }],
      220,
      "cubic-bezier(0.16, 1, 0.3, 1)",
    );
    swapAnimationsRef.current = nextAnimations;
  };
  const [editing, setEditing] = useState(workingText !== item.working_text);
  const [task, setTask] = useState(item.analysis?.task_type ?? learningTaskForKind(item.kind));
  const [managementOpen, setManagementOpen] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const managementRef = useRef<HTMLDivElement>(null);
  const managementButtonRef = useRef<HTMLButtonElement>(null);
  const { menuRef: managementMenuRef, mounted: managementMenuMounted } = useDropdownMenuMotion(managementOpen);
  useDismissibleLayer(managementOpen, managementRef, () => setManagementOpen(false));

  const busy = workspace.isItemBusy(item.id);
  const archived = item.status === "archived";
  const workingTextDirty = workingText !== item.working_text;
  const canUseAi = Boolean(workspace.preferences.profileId && workspace.preferences.model.trim());
  const aiIsPrimary = canUseAi && !item.analysis;
  const analysisDisabled = busy || archived || !canUseAi || !workingText.trim();
  const analyzing = workspace.busyByItem[item.id] === "analysis";
  const translating = workspace.busyByItem[item.id] === "translate";
  const generating = workspace.busyByItem[item.id] === "draft";
  const streamingAnalysis = useStreamingLearningAnalysis(analyzing ? item.id : null);
  const hasStreamingContent = hasPartialLearningAnalysisContent(streamingAnalysis?.partial);
  const textLabel = t(`learning.detail.textLabels.${item.kind}`);
  const selectedTerm = item.selected_text?.trim();
  const importedEntries = item.dictionary_entries.filter((entry) => Boolean(entry.dictionary?.trim()));
  const primaryEntry = importedEntries.find((entry) => entry.term.trim() === selectedTerm)
    ?? importedEntries[0]
    ?? item.dictionary_entries.find((entry) => entry.term.trim() === selectedTerm)
    ?? item.dictionary_entries[0];
  const otherEntries = item.dictionary_entries.filter((entry) => entry !== primaryEntry);
  const collapsedEntries = item.kind === "word" ? otherEntries : item.dictionary_entries;
  const wordReading = primaryEntry?.reading || item.analysis?.reading;

  const swapWithTranslationPatch = item.kind !== "word"
    ? buildSwapItemTextPatch(
      item,
      workingText,
      "",
      workspace.preferences.defaultSpeakingLanguage,
      languages.explainInLanguage,
    )
    : null;
  const prepareWorkingText = async (): Promise<boolean> => {
    if (archived) return false;
    if (!workingTextDirty) return true;
    const saved = await workspace.updateWorkingText(item.id, workingText);
    if (saved) {
      workspace.editItem(item.id, { workingText: undefined });
      setEditing(false);
    }
    return Boolean(saved);
  };
  const analyze = async (taskType: LearningTaskType, focus?: LearningAnalysisFocus) => {
    if (analysisDisabled || !await prepareWorkingText()) return;
    setEditing(false);
    await workspace.analyze(item.id, taskType, focus, {
      speakingLanguage: languages.effectiveSpeakingLanguage,
      explanationLanguage: languages.explainInLanguage,
    });
  };
  const retranslateItem = async () => {
    if (busy || archived || !workingText.trim()) return;
    if (!await prepareWorkingText()) return;
    setEditing(false);
    await workspace.translateItem(item.id, {
      targetLanguage: languages.explainInLanguage,
      speakingLanguage: languages.effectiveSpeakingLanguage,
    });
  };
  const openCard = async () => {
    if (!draft && cardType !== "fill_blank") {
      if (busy || archived || !await prepareWorkingText()) return;
      const generated = await workspace.generateDraft(item.id, cardType, {
        templateId,
      });
      if (!generated) return;
      workspace.editItem(item.id, { cardType: undefined, templateId: undefined, draft: undefined });
    }
    onViewChange("card");
  };
  const deleteItem = async () => {
    if (deleting) return;
    setDeleting(true);
    try {
      await workspace.deleteItem(item.id);
    } finally {
      setDeleting(false);
      setConfirmDelete(false);
    }
  };

  return (
    <div className="learning-detail-content">
      <header className="learning-detail-header">
        <div className="learning-detail-title">
          <span>{t(`learning.kinds.${item.kind}`)} · {t(`learning.statuses.${item.status}`)}</span>
          <h2 className={item.kind === "word" ? "learning-word-title" : undefined}>{item.kind === "word" ? item.selected_text || primaryEntry?.term || item.working_text : t(`learning.detail.titles.${item.kind}`)}</h2>
          {item.kind === "word" && wordReading && <p className="learning-word-reading" lang={item.source_language ?? undefined}>{wordReading}</p>}
        </div>
        <div className="learning-detail-header-controls">
          <div className="learning-detail-navigation">
            <button className="secondary-button learning-back-button" type="button" onClick={onBack}><ArrowLeft size={15} />{t("learning.inbox.title")}</button>
            <div className="learning-tabs" data-active-index={view === "card" ? 1 : 0} role="group" aria-label={t("learning.detail.views")}>
              <button type="button" className={view === "study" ? "active" : ""} aria-pressed={view === "study"} onClick={() => onViewChange("study")}><BookOpenText size={15} />{t("learning.detail.study")}</button>
              <button type="button" className={view === "card" ? "active" : ""} aria-pressed={view === "card"} onClick={() => onViewChange("card")}><CreditCard size={15} />{t("learning.detail.card")}</button>
            </div>
          </div>
          <div className="learning-item-management" ref={managementRef} onKeyDown={(event) => {
            if (event.key === "Escape") managementButtonRef.current?.focus();
          }}>
            <button
              className="secondary-button"
              type="button"
              ref={managementButtonRef}
              aria-label={t("learning.actions.more")}
              data-tooltip={t("learning.actions.more")}
              aria-expanded={managementOpen}
              aria-controls={managementOpen ? `learning-item-actions-${item.id}` : undefined}
              onClick={() => setManagementOpen(!managementOpen)}
            ><MoreHorizontal size={18} /></button>
            {managementMenuMounted && (
              <div
                className="dropdown-menu learning-management-menu"
                id={`learning-item-actions-${item.id}`}
                ref={managementMenuRef}
                role="group"
                aria-label={t("learning.actions.more")}
                aria-hidden={!managementOpen}
                inert={!managementOpen}
              >
                <button className="dropdown-option" type="button" disabled={busy} onClick={() => {
                  setManagementOpen(false);
                  void (archived ? workspace.restoreItem(item.id) : workspace.archiveItem(item.id));
                }}>
                  {archived ? <RotateCcw size={14} /> : <Archive size={14} />}
                  {t(archived ? "learning.actions.restore" : "learning.actions.archive")}
                </button>
                <button className="dropdown-option learning-delete-action" type="button" disabled={busy} onClick={() => {
                  setManagementOpen(false);
                  setConfirmDelete(true);
                }}><Trash2 size={14} />{t("learning.actions.delete")}</button>
              </div>
            )}
          </div>
        </div>
      </header>

      <div className="learning-detail-scroll" ref={scrollRef} onScroll={onScroll} data-floating-boundary>
        {workspace.itemErrors[item.id] && (
          <InlineAlert tone="error" compact className="learning-error">
            {workspace.itemErrors[item.id]}
          </InlineAlert>
        )}

        <div className="learning-detail-view" hidden={view !== "study"}>
          <section className="learning-copy-section">
            {item.kind === "word" && primaryEntry && (
              <div className="learning-dictionary-meaning">
                <span>{t("learning.detail.dictionarySnapshot")}{primaryEntry.dictionary ? ` · ${primaryEntry.dictionary}` : ""}</span>
                <p>{primaryEntry.definition}</p>
              </div>
            )}
            <div className="learning-section-heading">
              <h3>{textLabel}</h3>
              <div className="learning-section-heading-actions">
                {workingTextDirty && <span role="status">{t("learning.detail.unsaved")}</span>}
                {!editing && <button className="secondary-button" type="button" disabled={busy || archived} onClick={() => setEditing(true)}>{t("learning.detail.edit")}</button>}
              </div>
            </div>
            {editing ? (
              <>
                <p className="learning-inline-hint">{t("learning.detail.correctionHint")}</p>
                <div className="learning-field">
                  <textarea
                    aria-label={textLabel}
                    value={workingText}
                    disabled={busy || archived}
                    onChange={(event) => workspace.editItem(item.id, { workingText: event.target.value })}
                    onKeyDown={(event) => {
                      if (isImeComposingEvent(event)) return;
                      if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
                        event.preventDefault();
                        if (!busy && !archived && workingText.trim()) {
                          void prepareWorkingText().then((saved) => saved && setEditing(false));
                        }
                      } else if (event.key === "Escape") {
                        event.preventDefault();
                        workspace.editItem(item.id, { workingText: undefined });
                        setEditing(false);
                      }
                    }}
                  />
                </div>
                <div className="learning-copy-actions">
                  <button className="secondary-button" type="button" disabled={busy} onClick={() => {
                    workspace.editItem(item.id, { workingText: undefined });
                    setEditing(false);
                  }}>{t("common.cancel")}</button>
                  <button className="primary-button" type="button" disabled={busy || archived || !workingText.trim()} onClick={() => void prepareWorkingText().then((saved) => saved && setEditing(false))}>
                    <Save size={15} />{t("learning.detail.saveWorkingText")}
                  </button>
                </div>
              </>
            ) : <p className="learning-reading-text" lang={item.source_language ?? undefined}>
              {item.kind === "word" && item.selected_text
                ? renderHighlightedText(workingText, item.selected_text, languages.effectiveSpeakingLanguage ?? item.source_language)
                : <RubyText text={workingText} language={languages.effectiveSpeakingLanguage ?? item.source_language} />}
            </p>}
            {(item.source_translation || item.kind !== "word") && (
              <div className="learning-source-translation">
                <div className="learning-source-translation-header">
                  <span>{t("learning.detail.sourceTranslation")}</span>
                  <div className="learning-source-translation-actions">
                    {item.kind !== "word" && (
                      <button
                        className="secondary-button learning-retranslate-button"
                        type="button"
                        aria-busy={translating}
                        disabled={busy || archived || !workingText.trim()}
                        onClick={() => void retranslateItem()}
                      >
                        {translating
                          ? <RefreshCw className="learning-spin" size={13} aria-hidden="true" />
                          : <Languages size={13} aria-hidden="true" />}
                        {t(translating ? "translation.translating" : item.source_translation ? "translation.retry" : "translation.action")}
                      </button>
                    )}
                    {swapWithTranslationPatch && (
                      <button
                        className="secondary-button learning-swap-translation-button"
                        type="button"
                        disabled={busy || archived}
                        onClick={() => {
                          void workspace.patchItem(item.id, swapWithTranslationPatch).then((saved) => {
                            if (!saved) return;
                            workspace.editItem(item.id, {
                              workingText: undefined,
                              speakingLanguage: undefined,
                              explanationLanguage: undefined,
                            });
                            setEditing(false);
                          });
                        }}
                      >
                        <ArrowLeftRight size={13} aria-hidden="true" />
                        {t("learning.detail.swapWithTranslation")}
                      </button>
                    )}
                  </div>
                </div>
                {item.source_translation && (
                  <p className="learning-reading-text" lang={languages.explainInLanguage}>
                    <RubyText text={item.source_translation} language={languages.explainInLanguage} />
                  </p>
                )}
              </div>
            )}
            {workspace.preferences.showOriginalSource !== false && workingText !== item.source_text && <details className="learning-disclosure">
              <summary>{t("learning.detail.viewSource")}<ChevronDown size={15} aria-hidden="true" /></summary>
              <div className="learning-disclosure-body">
                <span className="learning-inline-hint">{t("learning.detail.sourceText")}</span>
                <p className="learning-reading-text" lang={item.source_language ?? undefined}>
                  <RubyText text={item.source_text} language={item.source_language} />
                </p>
              </div>
            </details>}
            {collapsedEntries.length > 0 && (
              <details className="learning-dictionary-snapshot">
                <summary>
                  <span>{t(item.kind === "word" ? "learning.detail.moreDefinitions" : "learning.detail.dictionarySnapshot")}</span>
                  <span className="learning-dictionary-count">{collapsedEntries.length}</span>
                  <ChevronDown size={15} aria-hidden="true" />
                </summary>
                <div className="learning-dictionary-entries">
                  {collapsedEntries.map((entry, index) => (
                    <p key={`${entry.dictionary ?? "local"}-${entry.term}-${index}`}><strong>{entry.term}{entry.reading ? ` · ${entry.reading}` : ""}{entry.dictionary ? ` · ${entry.dictionary}` : ""}</strong>{entry.definition}</p>
                  ))}
                </div>
              </details>
            )}
            <div className="learning-copy-actions">
              <button className={aiIsPrimary ? "secondary-button" : "primary-button"} type="button" aria-busy={generating} disabled={busy || (!draft && (archived || !workingText.trim()))} onClick={() => void openCard()}>
                {generating ? <RefreshCw className="learning-spin" size={15} /> : draft ? <Pencil size={15} /> : <CreditCard size={15} />}{t(generating ? "common.loading" : draft ? "learning.card.openDraft" : workingTextDirty ? "learning.card.saveAndCreate" : "learning.card.create")}
              </button>
            </div>
          </section>

          <section className="learning-ai-section">
            <div className="learning-section-heading learning-ai-heading">
              <h3><Sparkles size={16} aria-hidden="true" />{t("learning.ai.title")}</h3>
            </div>
            <div className="learning-ai-language-bar">
              <div className="learning-control-field" ref={speakingFieldRef}>
                <span>{t("learning.ai.speaking")}</span>
                <DropdownField
                  compact
                  floating
                  label={t("learning.ai.speaking")}
                  value={languages.speakingValue}
                  options={speakingOptions}
                  disabled={busy || archived}
                  onChange={(value) => workspace.editItem(item.id, { speakingLanguage: value })}
                />
              </div>
              <button
                ref={swapButtonRef}
                className="secondary-button learning-swap-button"
                type="button"
                disabled={busy || archived || !languages.canSwap}
                aria-label={t("learning.ai.swapLanguages")}
                data-tooltip={swapTooltip}
                onClick={handleSwapLanguages}
              >
                <ArrowLeftRight size={14} aria-hidden="true" />
              </button>
              <div className="learning-control-field" ref={explainInFieldRef}>
                <span>{t("learning.ai.explainIn")}</span>
                <DropdownField
                  compact
                  floating
                  label={t("learning.ai.explainIn")}
                  value={languages.explainInLanguage}
                  options={explainInOptions}
                  disabled={busy || archived}
                  onChange={(value) => workspace.editItem(item.id, { explanationLanguage: value })}
                />
              </div>
              <div className="learning-control-field learning-level-field">
                <span>{t("learning.ai.explanationLevel")}</span>
                <DropdownField
                  compact
                  floating
                  label={t("learning.ai.explanationLevel")}
                  value={workspace.preferences.explanationLevel ?? "beginner"}
                  options={[
                    { value: "beginner", label: t("learning.ai.levels.beginner") },
                    { value: "intermediate", label: t("learning.ai.levels.intermediate") },
                    { value: "advanced", label: t("learning.ai.levels.advanced") },
                  ]}
                  disabled={busy || archived}
                  onChange={(value) => workspace.setExplanationLevel?.(value)}
                />
              </div>
            </div>
            <div className="learning-task-actions">
              <div className="learning-control-field">
                <span>{t("learning.ai.mode")}</span>
                <DropdownField
                  compact
                  floating
                  label={t("learning.ai.mode")}
                  value={task}
                  options={(["contextual_word_explanation", "sentence_analysis", "word_for_word_breakdown", "session_review"] as const).map((value) => ({ value, label: t(`learning.ai.tasks.${value}`) }))}
                  disabled={busy || archived}
                  onChange={(value) => setTask(value as LearningTaskType)}
                />
              </div>
              <button className={aiIsPrimary || (canUseAi && workingTextDirty) ? "primary-button" : "secondary-button"} type="button" aria-busy={analyzing} disabled={analysisDisabled} onClick={() => void analyze(task)}>
                {analyzing && <RefreshCw className="learning-spin" size={15} />}
                {t(analyzing ? "learning.ai.analyzing" : workingTextDirty ? "learning.ai.saveAndAnalyze" : item.analysis?.task_type === task ? "learning.ai.reanalyze" : "learning.ai.analyze")}
              </button>
            </div>
            {!canUseAi && <div className="learning-ai-setup">
              <p className="learning-inline-hint">{t("learning.ai.configureHint")}</p>
              <button className="secondary-button" type="button" onClick={onOpenAiSettings}>{t("learning.ai.openSettings")}</button>
            </div>}
            {analyzing && (
              <div className="learning-analyzing-row">
                <p className="learning-inline-hint" role="status">
                  {t(streamingAnalysis?.stage === "repairing" ? "learning.ai.repairing" : "learning.ai.analyzing")}
                </p>
                {workspace.cancelAnalysis && (
                  <button className="secondary-button" type="button" onClick={() => workspace.cancelAnalysis(item.id)}>
                    {t("common.cancel")}
                  </button>
                )}
              </div>
            )}
            {analyzing && hasStreamingContent && streamingAnalysis ? (
              <LearningAnalysisView analysis={streamingAnalysis.partial} streaming showHeading={false} />
            ) : item.analysis && (
              <>
                <div className="learning-focus-actions" role="group" aria-label={t("learning.ai.quickFocus")}>
                  <span>{t("learning.ai.quickFocus")}</span>
                  {(["simpler", "examples", "compare"] as const).map((focus) => (
                    <button key={focus} type="button" disabled={analysisDisabled} onClick={() => void analyze(item.analysis!.task_type, focus)}>{t(`learning.ai.focus.${focus}`)}</button>
                  ))}
                </div>
                {(item.analysis_stale || workingTextDirty) && <p className="learning-stale-notice" role="status">
                  <TriangleAlert size={14} aria-hidden="true" />
                  <span>{t("learning.analysis.stale")}</span>
                </p>}
                <LearningAnalysisView analysis={item.analysis} showHeading={false} />
              </>
            )}
          </section>
        </div>

        <div className="learning-detail-view" hidden={view !== "card"}>
          <LearningCardEditor
            item={item}
            workspace={workspace}
            ankiEnabled={ankiEnabled}
            ankiAvailable={ankiAvailable}
            workingText={workingText}
            active={view === "card"}
            speakingLanguage={languages.effectiveSpeakingLanguage}
            explanationLanguage={languages.explainInLanguage}
            prepareWorkingText={prepareWorkingText}
            appendFeedback={appendFeedback}
            onAppendFeedbackChange={setAppendFeedback}
            onOpenCardTemplates={onOpenCardTemplates}
          />
        </div>
      </div>
      <Popconfirm
        open={confirmDelete}
        anchorRef={managementButtonRef}
        title={t("learning.actions.delete")}
        message={t("learning.actions.deleteConfirm")}
        confirmLabel={t("learning.actions.delete")}
        busy={deleting}
        icon={<Trash2 size={15} />}
        returnFocusRef={managementButtonRef}
        onClose={() => setConfirmDelete(false)}
        onConfirm={deleteItem}
      />
    </div>
  );
}

function renderHighlightedText(text: string, term: string, language?: string | null) {
  if (/^[A-Za-z0-9'-]+$/.test(term)) {
    const escaped = term.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    const pattern = new RegExp(`((?<![A-Za-z0-9'])${escaped}(?![A-Za-z0-9']))`, "gi");
    return text.split(pattern).map((part, index) => (
      index % 2 === 1
        ? <mark key={index}><RubyText text={part} language={language} /></mark>
        : <span key={index}><RubyText text={part} language={language} /></span>
    ));
  }
  return text.split(term).map((part, index) => (
    <span key={index}>
      {index > 0 && <mark><RubyText text={term} language={language} /></mark>}
      <RubyText text={part} language={language} />
    </span>
  ));
}
