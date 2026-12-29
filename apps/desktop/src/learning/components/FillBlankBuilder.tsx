import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { ArrowLeftRight, Check, Dices, Pencil, RefreshCw, RotateCcw, Shuffle, Sparkles, X } from "lucide-react";

import { localizedLanguageName } from "../../translation/translation-languages";
import { localizedError } from "../../shared/app-utils";
import { isImeComposingEvent } from "../../shared/lib/ime";
import { buildSwapItemTextPatch } from "../language-control";
import {
  DEFAULT_FILL_BLANK_CHOICE_COUNT,
  FILL_BLANK_PREPARE_DEBOUNCE_MS,
  MAX_FILL_BLANK_CHOICES,
  MIN_FILL_BLANK_CHOICES,
  applyNativeTokenSelection,
  beginEditingManualNative,
  buildBlankedSentence,
  buildLocalPrepareFallback,
  cancelManualNativeEdit,
  commitManualNativeDraft,
  createInitialManualNativeState,
  formatFillBlankDraft,
  highlightedNativeIds,
  hoveredCounterpartIds,
  matchSpansToTokenIds,
  pickRandomBlankIds,
  resolveFillBlankSelectionState,
  selectedSpansFromTokenIds,
  shouldShowManualNativeInput,
  shuffleFillBlankCardData,
  toggleLearningToken,
  toggleNativeToken,
  toggleNativeTranslationBlock,
  tokenizeSentenceLocally,
  updateManualNativeDraft,
  type ManualNativeState,
} from "../fill-blank";
import type { LearningWorkspaceController } from "../hooks/useLearningWorkspace";
import type {
  FillBlankPrepareResponse,
  FillBlankSpan,
  LearningCardDraft,
  LearningItem,
} from "../types";

export interface FillBlankSelectionState {
  nativeSentence: string;
  blanks: FillBlankSpan[];
  selectedNativeTexts: string[];
  canGenerate: boolean;
}

export function FillBlankBuilder({
  item,
  active,
  workingText,
  speakingLanguage,
  explanationLanguage,
  canUseAi,
  disabled,
  draft,
  workspace,
  onSelectionChange,
  onUpdateDraft,
}: {
  item: LearningItem;
  active: boolean;
  workingText: string;
  speakingLanguage: string | null;
  explanationLanguage: string;
  canUseAi: boolean;
  disabled: boolean;
  draft: LearningCardDraft | null | undefined;
  workspace: LearningWorkspaceController;
  onSelectionChange: (state: FillBlankSelectionState) => void;
  onUpdateDraft: (nextDraft: LearningCardDraft) => void;
}) {
  const { t, i18n } = useTranslation();
  const tRef = useRef(t);
  tRef.current = t;
  const locale = i18n.resolvedLanguage ?? workspace.locale ?? "en-US";
  const prefs = workspace.fillBlankPreferences ?? {
    includeNativeOnFront: false,
    choiceCount: DEFAULT_FILL_BLANK_CHOICE_COUNT,
  };

  const [manualNative, setManualNative] = useState<ManualNativeState>(createInitialManualNativeState);
  const [aiPrepared, setAiPrepared] = useState<FillBlankPrepareResponse | null>(null);
  const [preparing, setPreparing] = useState(false);
  const [prepareError, setPrepareError] = useState("");
  const [retryCounter, setRetryCounter] = useState(0);
  const [selectedLearningIds, setSelectedLearningIds] = useState<Set<number>>(() => new Set());
  const [pendingNativeTexts, setPendingNativeTexts] = useState<string[]>([]);
  const [hovered, setHovered] = useState<{ side: "learning" | "native"; id: number } | null>(null);
  const initializedItemRef = useRef<string>("");
  const manualNativeInputRef = useRef<HTMLTextAreaElement>(null);
  const selectedSpansRef = useRef<FillBlankSpan[]>([]);
  const pendingNativeRef = useRef<string[]>([]);
  pendingNativeRef.current = pendingNativeTexts;

  useEffect(() => {
    if (!manualNative.editing) return;
    const element = manualNativeInputRef.current;
    if (!element || document.activeElement === element) return;
    element.focus();
    const length = element.value.length;
    element.setSelectionRange?.(length, length);
  }, [manualNative.editing]);

  const committedManualNative = manualNative.committed;

  const fallbackPrepared = useMemo(
    () => buildLocalPrepareFallback(
      item,
      workingText,
      committedManualNative,
      speakingLanguage,
      explanationLanguage,
    ),
    [committedManualNative, explanationLanguage, item, speakingLanguage, workingText],
  );

  const prepared = useMemo(() => {
    if (
      aiPrepared
      && aiPrepared.learning_sentence === workingText.trim()
      && (!committedManualNative || aiPrepared.native_sentence === committedManualNative)
    ) {
      return aiPrepared;
    }
    if (committedManualNative && aiPrepared && aiPrepared.learning_sentence === workingText.trim()) {
      return {
        ...aiPrepared,
        native_sentence: committedManualNative,
        native_tokens: tokenizeSentenceLocally(committedManualNative, explanationLanguage),
        alignments: [],
      };
    }
    return fallbackPrepared;
  }, [aiPrepared, committedManualNative, explanationLanguage, fallbackPrepared, workingText]);

  // Initialize selections when switching items or working text.
  useEffect(() => {
    const key = `${item.id}|${workingText.trim()}`;
    if (initializedItemRef.current === key) return;
    initializedItemRef.current = key;
    setManualNative(createInitialManualNativeState());
    setAiPrepared(null);
    setPrepareError("");
    setPendingNativeTexts([]);

    const draftData = draft?.card_type === "fill_blank" ? draft.fill_blank : null;
    if (draftData && draftData.learning_sentence === workingText.trim() && draftData.blanks.length > 0) {
      setSelectedLearningIds(matchSpansToTokenIds(draftData.blanks, fallbackPrepared.learning_tokens));
      return;
    }
    if (item.kind === "word" && item.selected_text?.trim()) {
      const needle = item.selected_text.trim();
      const matched = fallbackPrepared.learning_tokens.find(
        (token) => token.selectable && token.text === needle,
      ) ?? fallbackPrepared.learning_tokens.find(
        (token) => token.selectable && token.text.includes(needle),
      );
      if (matched) {
        setSelectedLearningIds(new Set([matched.id]));
        return;
      }
    }
    setSelectedLearningIds(new Set());
  }, [draft, fallbackPrepared.learning_tokens, item.id, item.kind, item.selected_text, workingText]);

  const selectedSpans = useMemo(
    () => selectedSpansFromTokenIds(selectedLearningIds, prepared.learning_tokens),
    [prepared.learning_tokens, selectedLearningIds],
  );
  selectedSpansRef.current = selectedSpans;

  const selectionState = useMemo(
    () => resolveFillBlankSelectionState({
      canUseAi,
      selectedBlankCount: selectedSpans.length,
      pendingNativeTexts,
    }),
    [canUseAi, pendingNativeTexts, selectedSpans.length],
  );

  // Auto-align when visible in Fill-in-the-Blank mode and AI is configured.
  useEffect(() => {
    if (!active || !canUseAi || !workingText.trim()) {
      setPreparing(false);
      if (!canUseAi) {
        setPendingNativeTexts((current) => (current.length > 0 ? [] : current));
        setHovered((current) => (current?.side === "native" ? null : current));
      }
      return;
    }
    const controller = new AbortController();
    let cancelled = false;
    let timerId: ReturnType<typeof setTimeout> | null = null;

    const runPrepare = () => {
      if (cancelled) return;
      setPreparing(true);
      setPrepareError("");

      void workspace.prepareFillBlank(
        item.id,
        {
          workingText,
          nativeText: committedManualNative || undefined,
          speakingLanguage,
          explanationLanguage,
        },
        controller.signal,
      ).then((response) => {
        if (cancelled || !response) return;
        setAiPrepared(response);
        setSelectedLearningIds((current) => {
          const preserved = matchSpansToTokenIds(selectedSpansRef.current, response.learning_tokens);
          const pending = pendingNativeRef.current;
          if (pending.length > 0) {
            const pendingLower = new Set(pending.map((text) => text.trim().toLowerCase()));
            let next = new Set(preserved);
            for (const nativeToken of response.native_tokens) {
              if (!nativeToken.selectable) continue;
              if (pendingLower.has(nativeToken.text.trim().toLowerCase())) {
                const toggled = toggleNativeToken(
                  next,
                  nativeToken.id,
                  response.alignments,
                  response.learning_tokens,
                );
                next = toggled.nextLearningIds;
              }
            }
            setPendingNativeTexts([]);
            if (next.size > 0) return next;
          }
          if (preserved.size > 0) return preserved;
          return current.size > 0 ? matchSpansToTokenIds(selectedSpansRef.current, response.learning_tokens) : new Set();
        });
      }).catch((reason) => {
        if (cancelled || (reason as { name?: string } | null)?.name === "AbortError") return;
        setPrepareError(localizedError(reason, tRef.current, "errors.learning.analysis"));
      }).finally(() => {
        if (!cancelled) setPreparing(false);
      });
    };

    const debounceMs = committedManualNative ? FILL_BLANK_PREPARE_DEBOUNCE_MS : 0;
    if (debounceMs > 0) {
      timerId = setTimeout(runPrepare, debounceMs);
    } else {
      runPrepare();
    }

    return () => {
      cancelled = true;
      if (timerId !== null) clearTimeout(timerId);
      controller.abort();
      setPreparing(false);
    };
  }, [
    active,
    canUseAi,
    committedManualNative,
    explanationLanguage,
    item.id,
    retryCounter,
    speakingLanguage,
    workingText,
    workspace.prepareFillBlank,
  ]);

  // Notify parent editor whenever selection state changes.
  useEffect(() => {
    onSelectionChange({
      nativeSentence: prepared.native_sentence,
      blanks: selectedSpans,
      selectedNativeTexts: selectionState.selectedNativeTexts,
      canGenerate: selectionState.canGenerate,
    });
  }, [
    onSelectionChange,
    prepared.native_sentence,
    selectedSpans,
    selectionState.canGenerate,
    selectionState.selectedNativeTexts,
  ]);

  const syncedNativeIds = useMemo(
    () => highlightedNativeIds(selectedLearningIds, prepared.alignments),
    [prepared.alignments, selectedLearningIds],
  );
  const hoverHighlights = useMemo(
    () => (hovered ? hoveredCounterpartIds(hovered.side, hovered.id, prepared.alignments) : null),
    [hovered, prepared.alignments],
  );
  const blankedPreview = useMemo(
    () => buildBlankedSentence(prepared.learning_sentence, selectedSpans),
    [prepared.learning_sentence, selectedSpans],
  );

  const handleToggleLearning = (tokenId: number) => {
    if (disabled) return;
    setSelectedLearningIds((current) => toggleLearningToken(current, tokenId, prepared.learning_tokens));
  };

  const handleToggleNative = (tokenId: number, tokenText: string) => {
    if (disabled || !selectionState.canSelectNative) return;
    const result = applyNativeTokenSelection({
      canUseAi: selectionState.canSelectNative,
      selectedLearningIds,
      pendingNativeTexts,
      nativeTokenId: tokenId,
      nativeTokenText: tokenText,
      alignments: prepared.alignments,
      learningTokens: prepared.learning_tokens,
    });
    if (result.blocked) return;
    if (result.aligned) {
      setSelectedLearningIds(result.nextLearningIds);
      return;
    }
    setPendingNativeTexts(result.nextPendingNativeTexts);
  };

  const handleRandom = () => {
    if (disabled) return;
    setPendingNativeTexts([]);
    setSelectedLearningIds((current) => pickRandomBlankIds(prepared.learning_tokens, current));
  };

  const handleClear = () => {
    if (disabled) return;
    setPendingNativeTexts([]);
    setSelectedLearningIds(new Set());
  };

  const applyDraftTransformation = useCallback((
    transform: (data: NonNullable<LearningCardDraft["fill_blank"]>) => NonNullable<LearningCardDraft["fill_blank"]>,
  ) => {
    if (!draft || draft.card_type !== "fill_blank" || !draft.fill_blank) return;
    const nextData = transform(draft.fill_blank);
    onUpdateDraft(formatFillBlankDraft(nextData, workspace.fillBlankSectionLabels(), draft));
  }, [draft, onUpdateDraft, workspace]);

  const handleToggleIncludeNative = (checked: boolean) => {
    workspace.setFillBlankPreferences({ includeNativeOnFront: checked });
    if (!draft || draft.card_type !== "fill_blank") return;
    if (draft.fill_blank) {
      const nextData = {
        ...draft.fill_blank,
        native_sentence: draft.fill_blank.native_sentence.trim() || prepared.native_sentence.trim(),
        include_native_on_front: checked,
      };
      onUpdateDraft(formatFillBlankDraft(nextData, workspace.fillBlankSectionLabels(), draft));
      return;
    }
    const nativeFallback = prepared.native_sentence.trim() || item.source_translation?.trim() || "";
    const nextTerm = toggleNativeTranslationBlock(
      draft.term,
      nativeFallback,
      workspace.fillBlankSectionLabels().full_translation,
      checked,
    );
    onUpdateDraft({ ...draft, term: nextTerm });
  };

  const handleShuffleChoices = () => {
    applyDraftTransformation((data) => shuffleFillBlankCardData(data));
  };

  const swapPatch = item.kind !== "word"
    ? buildSwapItemTextPatch(
      item,
      workingText,
      prepared.native_sentence,
      workspace.preferences.defaultSpeakingLanguage,
      explanationLanguage,
    )
    : null;

  const handleSwapSides = async () => {
    if (disabled || !swapPatch) return;
    const saved = await workspace.patchItem(item.id, swapPatch);
    if (!saved) return;
    workspace.editItem(item.id, {
      workingText: undefined,
      speakingLanguage: undefined,
      explanationLanguage: undefined,
    });
    setManualNative(createInitialManualNativeState());
    setAiPrepared(null);
    setPendingNativeTexts([]);
    setSelectedLearningIds(new Set());
  };

  const learningLanguageName = speakingLanguage
    ? localizedLanguageName(speakingLanguage, locale)
    : t("learning.ai.autoSpeaking");
  const nativeLanguageName = localizedLanguageName(explanationLanguage, locale);
  const choiceProgress = `${((prefs.choiceCount - MIN_FILL_BLANK_CHOICES) / (MAX_FILL_BLANK_CHOICES - MIN_FILL_BLANK_CHOICES)) * 100}%`;

  const pendingNativeSet = useMemo(
    () => new Set(pendingNativeTexts.map((entry) => entry.trim().toLowerCase())),
    [pendingNativeTexts],
  );

  const showManualInput = shouldShowManualNativeInput(manualNative, prepared.native_tokens.length);

  const syncManualNativeHeight = useCallback(() => {
    const element = manualNativeInputRef.current;
    if (!element || element.offsetParent === null) return;
    const prevFlex = element.style.flex;
    element.style.flex = "0 0 auto";
    element.style.height = "auto";
    if (element.scrollHeight > 0) {
      const borderHeight = element.offsetHeight - element.clientHeight;
      element.style.height = `${element.scrollHeight + borderHeight}px`;
    }
    element.style.flex = prevFlex;
  }, []);

  useLayoutEffect(() => {
    if (!showManualInput) return;
    syncManualNativeHeight();
  }, [manualNative.draft, showManualInput, syncManualNativeHeight]);

  useEffect(() => {
    if (!showManualInput) return;
    const element = manualNativeInputRef.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    let lastWidth = element.clientWidth;
    const observer = new ResizeObserver(() => {
      if (element.clientWidth === lastWidth) return;
      lastWidth = element.clientWidth;
      syncManualNativeHeight();
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [showManualInput, syncManualNativeHeight]);

  const handleCommitManualNative = () => {
    const { next, committedChanged } = commitManualNativeDraft(manualNative);
    setManualNative(next);
    if (committedChanged) {
      setPendingNativeTexts([]);
    }
  };

  const handleCancelManualNative = () => {
    setManualNative((current) => cancelManualNativeEdit(current));
  };

  const handleEditManualNative = () => {
    if (disabled) return;
    setManualNative((current) => beginEditingManualNative(current, prepared.native_sentence));
  };

  return (
    <section className="learning-fill-blank-builder" aria-label={t("learning.card.types.fillBlank")}>
      <div className="learning-fill-blank-lanes">
        <div className="learning-fill-blank-lane">
          <div className="learning-fill-blank-lane-header">
            <span className="learning-card-preview-pill">
              {t("learning.card.fillBlank.learningSentence", { language: learningLanguageName })}
            </span>
            {preparing && (
              <span className="learning-fill-blank-status">
                <RefreshCw className="learning-spin" size={12} aria-hidden="true" />
                {t("learning.card.fillBlank.aligning")}
              </span>
            )}
            {!preparing && prepareError && canUseAi && (
              <button
                type="button"
                className="secondary-button learning-fill-blank-retry"
                onClick={() => setRetryCounter((count) => count + 1)}
              >
                <RotateCcw size={12} aria-hidden="true" />
                {t("learning.card.fillBlank.retryAlign")}
              </button>
            )}
          </div>
          <div className="learning-fill-blank-tokens" lang={speakingLanguage ?? item.source_language ?? undefined}>
            {prepared.learning_tokens.map((token) => {
              if (!token.selectable) {
                return <span key={token.id} className="learning-token-punct">{token.text}</span>;
              }
              const isSelected = selectedLearningIds.has(token.id);
              const isAlignedHover = !isSelected && Boolean(hoverHighlights?.learning.has(token.id));
              return (
                <button
                  key={token.id}
                  type="button"
                  disabled={disabled}
                  aria-pressed={isSelected}
                  className={`learning-token-chip${isSelected ? " is-selected" : ""}${isAlignedHover ? " is-aligned-hover" : ""}`}
                  onClick={() => handleToggleLearning(token.id)}
                  onMouseEnter={() => setHovered({ side: "learning", id: token.id })}
                  onMouseLeave={() => setHovered(null)}
                >
                  {token.text}
                </button>
              );
            })}
          </div>
        </div>

        <div className="learning-fill-blank-lane">
          <div className="learning-fill-blank-lane-header">
            <span className="learning-card-preview-pill">
              {t("learning.card.fillBlank.nativeSentence", { language: nativeLanguageName })}
            </span>
            {!showManualInput ? (
              <button
                type="button"
                className="secondary-button learning-fill-blank-retry"
                disabled={disabled}
                onClick={handleEditManualNative}
              >
                <Pencil size={12} aria-hidden="true" />
                {t("common.edit")}
              </button>
            ) : (
              <div className="learning-fill-blank-lane-actions">
                {manualNative.draft.trim() && (
                  <button
                    type="button"
                    className="secondary-button learning-fill-blank-retry"
                    disabled={disabled}
                    onMouseDown={(event) => event.preventDefault()}
                    onClick={handleCommitManualNative}
                  >
                    <Check size={12} aria-hidden="true" />
                    {t("common.save")}
                  </button>
                )}
                {manualNative.editing && prepared.native_tokens.length > 0 && (
                  <button
                    type="button"
                    className="secondary-button learning-fill-blank-retry"
                    disabled={disabled}
                    onMouseDown={(event) => event.preventDefault()}
                    onClick={handleCancelManualNative}
                  >
                    <X size={12} aria-hidden="true" />
                    {t("common.cancel")}
                  </button>
                )}
              </div>
            )}
          </div>
          {!showManualInput ? (
            selectionState.canSelectNative ? (
              <div className="learning-fill-blank-tokens" lang={explanationLanguage}>
                {prepared.native_tokens.map((token) => {
                  if (!token.selectable) {
                    return <span key={token.id} className="learning-token-punct">{token.text}</span>;
                  }
                  const isSelected = syncedNativeIds.has(token.id)
                    || pendingNativeSet.has(token.text.trim().toLowerCase());
                  const isAlignedHover = !isSelected && Boolean(hoverHighlights?.native.has(token.id));
                  return (
                    <button
                      key={token.id}
                      type="button"
                      disabled={disabled}
                      aria-pressed={isSelected}
                      className={`learning-token-chip${isSelected ? " is-selected" : ""}${isAlignedHover ? " is-aligned-hover" : ""}`}
                      onClick={() => handleToggleNative(token.id, token.text)}
                      onMouseEnter={() => setHovered({ side: "native", id: token.id })}
                      onMouseLeave={() => setHovered(null)}
                    >
                      {token.text}
                    </button>
                  );
                })}
              </div>
            ) : (
              <p className="learning-fill-blank-native-readonly" lang={explanationLanguage}>
                {prepared.native_sentence}
              </p>
            )
          ) : (
            <div className="learning-field learning-fill-blank-native-field">
              <textarea
                ref={manualNativeInputRef}
                rows={3}
                lang={explanationLanguage}
                aria-label={t("learning.card.fillBlank.nativeSentence", { language: nativeLanguageName })}
                value={manualNative.draft}
                disabled={disabled}
                placeholder={t("learning.card.fillBlank.nativePlaceholder")}
                onChange={(event) => setManualNative((current) => updateManualNativeDraft(current, event.target.value))}
                onKeyDown={(event) => {
                  if (isImeComposingEvent(event)) return;
                  if (event.key === "Enter" && !event.shiftKey) {
                    event.preventDefault();
                    handleCommitManualNative();
                  } else if (event.key === "Escape") {
                    event.preventDefault();
                    handleCancelManualNative();
                  }
                }}
                onBlur={handleCommitManualNative}
              />
            </div>
          )}
        </div>
      </div>

      <div className="learning-fill-blank-controls">
        <div className="learning-fill-blank-control-buttons">
          <button
            type="button"
            className="secondary-button"
            disabled={disabled || prepared.learning_tokens.every((token) => !token.selectable)}
            onClick={handleRandom}
          >
            <Dices size={14} aria-hidden="true" />
            {t("learning.card.fillBlank.random")}
          </button>
          <button
            type="button"
            className="secondary-button"
            disabled={disabled || (selectedLearningIds.size === 0 && selectionState.selectedNativeTexts.length === 0)}
            onClick={handleClear}
          >
            <X size={14} aria-hidden="true" />
            {t("learning.card.fillBlank.clear")}
          </button>
          {draft?.card_type === "fill_blank" && draft.fill_blank && draft.fill_blank.choices.length > 1 && (
            <button
              type="button"
              className="secondary-button"
              disabled={disabled}
              onClick={handleShuffleChoices}
            >
              <Shuffle size={14} aria-hidden="true" />
              {t("learning.card.fillBlank.shuffleChoices")}
            </button>
          )}
          {swapPatch && (
            <button
              type="button"
              className="secondary-button"
              disabled={disabled}
              onClick={() => void handleSwapSides()}
            >
              <ArrowLeftRight size={14} aria-hidden="true" />
              {t("learning.card.fillBlank.swapSides")}
            </button>
          )}
        </div>

        <div className="learning-fill-blank-control-options">
          <label className={`range-field learning-fill-blank-choices-field${disabled ? " disabled" : ""}`}>
            <span className="range-field-header">
              <span>{t("learning.card.fillBlank.choices")}</span>
              <output>{t("learning.card.fillBlank.choiceCountOption", { count: prefs.choiceCount })}</output>
            </span>
            <input
              type="range"
              className="range-input"
              min={MIN_FILL_BLANK_CHOICES}
              max={MAX_FILL_BLANK_CHOICES}
              step={1}
              value={prefs.choiceCount}
              disabled={disabled}
              aria-label={t("learning.card.fillBlank.choices")}
              style={{ "--range-progress": choiceProgress } as CSSProperties}
              onChange={(event) => workspace.setFillBlankPreferences({ choiceCount: Number(event.target.value) })}
            />
          </label>
          <button
            type="button"
            role="switch"
            aria-checked={prefs.includeNativeOnFront}
            disabled={disabled}
            className="learning-fill-blank-toggle"
            onClick={() => handleToggleIncludeNative(!prefs.includeNativeOnFront)}
          >
            <span>{t("learning.card.fillBlank.includeNativeOnFront")}</span>
            <span className="switch-track" aria-hidden="true"><span /></span>
          </button>
        </div>
      </div>

      {selectedSpans.length > 0 ? (
        <div className="learning-fill-blank-preview">
          <div className="learning-fill-blank-preview-row">
            <span>{t("learning.card.fillBlank.previewLabel")}</span>
            <div className="learning-fill-blank-preview-text">
              <p className="learning-reading-text" lang={speakingLanguage ?? item.source_language ?? undefined}>
                {blankedPreview}
              </p>
              {prepared.native_sentence.trim() && (
                <div
                  className="motion-reveal learning-fill-blank-native-reveal"
                  data-open={prefs.includeNativeOnFront ? "true" : "false"}
                  aria-hidden={!prefs.includeNativeOnFront}
                >
                  <div className="motion-reveal-clip">
                    <p className="learning-fill-blank-preview-native" lang={explanationLanguage}>
                      {prepared.native_sentence.trim()}
                    </p>
                  </div>
                </div>
              )}
            </div>
          </div>
          <div className="learning-fill-blank-preview-row">
            <span>{t("learning.card.fillBlank.answerOrderLabel")}</span>
            <p className="learning-fill-blank-answers">{selectedSpans.map((span) => span.text).join(", ")}</p>
          </div>
        </div>
      ) : selectionState.showPendingNativePreview ? (
        <div className="learning-fill-blank-preview">
          <div className="learning-fill-blank-preview-row">
            <span>{t("learning.card.fillBlank.pendingNativeLabel")}</span>
            <p className="learning-fill-blank-answers">{selectionState.selectedNativeTexts.join(", ")}</p>
          </div>
        </div>
      ) : null}

      {!canUseAi && (
        <p className="learning-inline-hint learning-fill-blank-ai-hint">
          <Sparkles size={13} aria-hidden="true" />
          <span>{t("learning.card.fillBlank.noAiHint")}</span>
        </p>
      )}
      {prepareError && <p className="learning-inline-hint">{prepareError}</p>}
    </section>
  );
}
