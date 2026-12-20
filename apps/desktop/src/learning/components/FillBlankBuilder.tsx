import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { ArrowLeftRight, Dices, RefreshCw, RotateCcw, Shuffle, Sparkles, X } from "lucide-react";

import { localizedLanguageName } from "../../translation/translation-languages";
import { localizedError } from "../../shared/app-utils";
import { buildSwapItemTextPatch } from "../language-control";
import {
  DEFAULT_FILL_BLANK_CHOICE_COUNT,
  MAX_FILL_BLANK_CHOICES,
  MIN_FILL_BLANK_CHOICES,
  buildBlankedSentence,
  buildLocalPrepareFallback,
  formatFillBlankDraft,
  highlightedNativeIds,
  hoveredCounterpartIds,
  matchSpansToTokenIds,
  pickRandomBlankIds,
  selectedSpansFromTokenIds,
  shuffleFillBlankCardData,
  toggleLearningToken,
  toggleNativeToken,
  toggleNativeTranslationBlock,
  tokenizeSentenceLocally,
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

  const [manualNativeText, setManualNativeText] = useState("");
  const [aiPrepared, setAiPrepared] = useState<FillBlankPrepareResponse | null>(null);
  const [preparing, setPreparing] = useState(false);
  const [prepareError, setPrepareError] = useState("");
  const [retryCounter, setRetryCounter] = useState(0);
  const [selectedLearningIds, setSelectedLearningIds] = useState<Set<number>>(() => new Set());
  const [pendingNativeTexts, setPendingNativeTexts] = useState<string[]>([]);
  const [hovered, setHovered] = useState<{ side: "learning" | "native"; id: number } | null>(null);
  const initializedItemRef = useRef<string>("");
  const selectedSpansRef = useRef<FillBlankSpan[]>([]);
  const pendingNativeRef = useRef<string[]>([]);
  pendingNativeRef.current = pendingNativeTexts;

  const fallbackPrepared = useMemo(
    () => buildLocalPrepareFallback(
      item,
      workingText,
      manualNativeText,
      speakingLanguage,
      explanationLanguage,
    ),
    [explanationLanguage, item, manualNativeText, speakingLanguage, workingText],
  );

  const prepared = useMemo(() => {
    if (
      aiPrepared
      && aiPrepared.learning_sentence === workingText.trim()
      && (!manualNativeText.trim() || aiPrepared.native_sentence === manualNativeText.trim())
    ) {
      return aiPrepared;
    }
    if (manualNativeText.trim() && aiPrepared && aiPrepared.learning_sentence === workingText.trim()) {
      return {
        ...aiPrepared,
        native_sentence: manualNativeText.trim(),
        native_tokens: tokenizeSentenceLocally(manualNativeText.trim(), explanationLanguage),
        alignments: [],
      };
    }
    return fallbackPrepared;
  }, [aiPrepared, explanationLanguage, fallbackPrepared, manualNativeText, workingText]);

  // Initialize selections when switching items or working text.
  useEffect(() => {
    const key = `${item.id}|${workingText.trim()}`;
    if (initializedItemRef.current === key) return;
    initializedItemRef.current = key;
    setManualNativeText("");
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

  // Auto-align when visible in Fill-in-the-Blank mode and AI is configured.
  useEffect(() => {
    if (!active || !canUseAi || !workingText.trim()) {
      setPreparing(false);
      return;
    }
    const controller = new AbortController();
    let cancelled = false;
    setPreparing(true);
    setPrepareError("");

    void workspace.prepareFillBlank(
      item.id,
      {
        workingText,
        nativeText: manualNativeText.trim() || undefined,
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

    return () => {
      cancelled = true;
      controller.abort();
      setPreparing(false);
    };
  }, [
    active,
    canUseAi,
    explanationLanguage,
    item.id,
    manualNativeText,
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
      selectedNativeTexts: pendingNativeTexts,
      canGenerate: selectedSpans.length > 0 || (canUseAi && pendingNativeTexts.length > 0),
    });
  }, [canUseAi, onSelectionChange, pendingNativeTexts, prepared.native_sentence, selectedSpans]);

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
    if (disabled) return;
    const result = toggleNativeToken(
      selectedLearningIds,
      tokenId,
      prepared.alignments,
      prepared.learning_tokens,
    );
    if (result.aligned) {
      setSelectedLearningIds(result.nextLearningIds);
      return;
    }
    setPendingNativeTexts((current) => (
      current.includes(tokenText)
        ? current.filter((entry) => entry !== tokenText)
        : [...current, tokenText]
    ));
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
    setManualNativeText("");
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
          </div>
          {prepared.native_tokens.length > 0 ? (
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
            <div className="learning-field">
              <input
                value={manualNativeText}
                disabled={disabled || preparing}
                placeholder={t("learning.card.fillBlank.nativePlaceholder")}
                onChange={(event) => setManualNativeText(event.target.value)}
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
            disabled={disabled || (selectedLearningIds.size === 0 && pendingNativeTexts.length === 0)}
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
      ) : pendingNativeTexts.length > 0 ? (
        <div className="learning-fill-blank-preview">
          <div className="learning-fill-blank-preview-row">
            <span>{t("learning.card.fillBlank.pendingNativeLabel")}</span>
            <p className="learning-fill-blank-answers">{pendingNativeTexts.join(", ")}</p>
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
