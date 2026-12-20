import { useEffect, useRef, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import {
  CARD_DEFINITION_MAX_LENGTH,
  CARD_TERM_MAX_LENGTH,
  type PreviewTextBlock,
  parsePreviewBlocks,
  serializePreviewBlock,
} from "../analysis-format";
import type { CardTemplateLayout, LearningCardDraft, LearningCardType } from "../types";
import {
  EditableStructuredBlocks,
  InlineAutoTextArea,
  type EditingBlockState,
} from "./EditableStructuredBlocks";

export function LearningCardPreview({
  itemId,
  draft,
  cardType,
  layout,
  back,
  onBackChange,
  editingBlock,
  onEditingBlockChange,
  disabled,
  frontTextRef,
  backTextRef,
  activeBlockTextRef,
  onUpdateField,
}: {
  itemId: number;
  draft: LearningCardDraft;
  cardType: LearningCardType;
  layout: CardTemplateLayout;
  back: boolean;
  onBackChange: (back: boolean) => void;
  editingBlock: EditingBlockState | null;
  onEditingBlockChange: (next: EditingBlockState | null) => void;
  disabled: boolean;
  frontTextRef: RefObject<HTMLTextAreaElement | null>;
  backTextRef: RefObject<HTMLTextAreaElement | null>;
  activeBlockTextRef: RefObject<HTMLTextAreaElement | null>;
  onUpdateField: <Key extends keyof LearningCardDraft>(key: Key, value: LearningCardDraft[Key]) => void;
}) {
  const { t } = useTranslation();
  const termBlocks = editingBlock?.field === "term" ? editingBlock.blocks : parsePreviewBlocks(draft.term);
  const defBlocks = editingBlock?.field === "definition" ? editingBlock.blocks : parsePreviewBlocks(draft.definition);
  const primaryTerm = termBlocks[0] ? (termBlocks[0].heading ? `【${termBlocks[0].heading}】\n${termBlocks[0].body}` : termBlocks[0].body) : "";
  const editingPrimaryTerm = editingBlock?.field === "term" && editingBlock.index === 0;
  const hasFrontNotes = termBlocks.length > 1;
  const readingOnFront = layout.front.includes("reading");
  const readingOnBack = layout.back.includes("reading");
  const termLabel = t(cardType === "vocabulary" ? "learning.card.term" : "learning.card.front");
  const showContextOnBack = Boolean(draft.context.trim() && draft.context.trim() !== primaryTerm.trim())
    || layout.back.includes("source_sentence");
  const fullTranslationHeading = t("learning.card.sections.fullTranslation");
  const nativeBlockIndex = !back && cardType === "fill_blank"
    ? termBlocks.findIndex((block, idx) => idx >= 1 && block.heading === fullTranslationHeading)
    : -1;
  const currentNativeBlock = nativeBlockIndex !== -1 ? termBlocks[nativeBlockIndex]! : null;
  const lastNativeBlockRef = useRef<PreviewTextBlock | null>(null);
  useEffect(() => {
    lastNativeBlockRef.current = null;
  }, [itemId]);
  if (currentNativeBlock) {
    lastNativeBlockRef.current = currentNativeBlock;
  }
  const displayNativeBlock = currentNativeBlock ?? (!back && cardType === "fill_blank" ? lastNativeBlockRef.current : null);
  const nativeOpen = currentNativeBlock !== null;
  const hasOtherFrontNotes = termBlocks.some((_, idx) => idx >= 1 && idx !== nativeBlockIndex);

  return (
    <section className="learning-card-preview" aria-label={t("learning.card.preview")}>
      <div className="learning-section-heading">
        <h3>{t("learning.card.preview")}</h3>
        <div className="learning-tabs" data-active-index={back ? 1 : 0} role="group" aria-label={t("learning.card.preview")}>
          <button type="button" className={!back ? "active" : ""} aria-pressed={!back} onClick={() => onBackChange(false)}>{t("learning.card.front")}</button>
          <button type="button" className={back ? "active" : ""} aria-pressed={back} onClick={() => onBackChange(true)}>{t("learning.card.back")}</button>
        </div>
      </div>
      <div className="learning-card-preview-content" key={back ? "back" : "front"}>
        {!back ? (
          <>
            <div className="learning-card-front-primary">
              <InlineAutoTextArea
                textRef={editingPrimaryTerm ? activeBlockTextRef : frontTextRef}
                className="learning-card-inline-textarea learning-reading-text"
                ariaLabel={termLabel}
                placeholder={termLabel}
                value={editingPrimaryTerm ? editingBlock.value : hasFrontNotes ? primaryTerm : draft.term}
                maxLength={CARD_TERM_MAX_LENGTH}
                disabled={disabled}
                onFocus={() => {
                  if (!hasFrontNotes || editingPrimaryTerm) return;
                  onEditingBlockChange({
                    field: "term",
                    index: 0,
                    blocks: termBlocks,
                    value: primaryTerm,
                  });
                }}
                onChange={(value) => {
                  if (!hasFrontNotes) {
                    onUpdateField("term", value);
                    return;
                  }
                  const baseBlocks = editingPrimaryTerm ? editingBlock.blocks : termBlocks;
                  const cleanHead = value.replace(/\r\n?/g, "\n").replace(/\n\s*\n+/g, "\n").trim();
                  const rest = baseBlocks.slice(1).map(serializePreviewBlock).filter(Boolean);
                  onEditingBlockChange({
                    field: "term",
                    index: 0,
                    blocks: baseBlocks,
                    value,
                  });
                  onUpdateField("term", [cleanHead, ...rest].filter(Boolean).join("\n\n"));
                }}
                onBlur={() => {
                  if (editingPrimaryTerm) onEditingBlockChange(null);
                }}
              />
              {displayNativeBlock && (
                <div
                  className="motion-reveal learning-card-native-reveal"
                  data-open={nativeOpen ? "true" : "false"}
                  aria-hidden={!nativeOpen}
                  inert={!nativeOpen}
                >
                  <div className="motion-reveal-clip">
                    <EditableStructuredBlocks
                      field="term"
                      startIndex={nativeOpen ? nativeBlockIndex : 0}
                      onlyIndex={nativeOpen ? nativeBlockIndex : 0}
                      blocks={nativeOpen ? termBlocks : [displayNativeBlock]}
                      fallbackLabel={termLabel}
                      className="learning-card-preview-front-notes learning-card-native-reveal-inner"
                      maxLength={CARD_TERM_MAX_LENGTH}
                      disabled={disabled || !nativeOpen}
                      editingBlock={nativeOpen ? editingBlock : null}
                      activeBlockTextRef={activeBlockTextRef}
                      onEditingBlockChange={onEditingBlockChange}
                      onUpdateField={onUpdateField}
                    />
                  </div>
                </div>
              )}
            </div>
            {readingOnFront && (
              <input
                className="learning-card-inline-input learning-card-preview-reading"
                aria-label={t("learning.card.reading")}
                placeholder={t("learning.card.reading")}
                value={draft.reading ?? ""}
                maxLength={500}
                disabled={disabled}
                onChange={(event) => onUpdateField("reading", event.target.value)}
              />
            )}
            {hasOtherFrontNotes && (
              <EditableStructuredBlocks
                field="term"
                startIndex={1}
                excludeIndex={nativeBlockIndex}
                blocks={termBlocks}
                fallbackLabel={termLabel}
                className="learning-card-preview-front-notes"
                maxLength={CARD_TERM_MAX_LENGTH}
                disabled={disabled}
                editingBlock={editingBlock}
                activeBlockTextRef={activeBlockTextRef}
                onEditingBlockChange={onEditingBlockChange}
                onUpdateField={onUpdateField}
              />
            )}
          </>
        ) : (
          <>
            <p className="learning-reading-text">{primaryTerm}</p>
            {draft.reading && readingOnFront && <p className="learning-card-preview-reading">{draft.reading}</p>}
            <div className="learning-card-preview-back">
              {!readingOnFront && readingOnBack && (
                <input
                  className="learning-card-inline-input learning-card-preview-reading"
                  aria-label={t("learning.card.reading")}
                  placeholder={t("learning.card.reading")}
                  value={draft.reading ?? ""}
                  maxLength={500}
                  disabled={disabled}
                  onChange={(event) => onUpdateField("reading", event.target.value)}
                />
              )}
              {defBlocks.length > 0 ? (
                <EditableStructuredBlocks
                  field="definition"
                  startIndex={0}
                  blocks={defBlocks}
                  fallbackLabel={t("learning.card.definition")}
                  className="learning-card-preview-definition"
                  maxLength={CARD_DEFINITION_MAX_LENGTH}
                  disabled={disabled}
                  editingBlock={editingBlock}
                  activeBlockTextRef={activeBlockTextRef}
                  onEditingBlockChange={onEditingBlockChange}
                  onUpdateField={onUpdateField}
                />
              ) : (
                <InlineAutoTextArea
                  textRef={backTextRef}
                  className="learning-card-inline-textarea learning-card-preview-definition-input"
                  ariaLabel={t("learning.card.definition")}
                  placeholder={t("learning.card.definition")}
                  value={draft.definition}
                  maxLength={CARD_DEFINITION_MAX_LENGTH}
                  disabled={disabled}
                  onChange={(value) => onUpdateField("definition", value)}
                />
              )}
              {showContextOnBack && (
                <div className="learning-source-translation">
                  <span>{t("learning.card.context")}</span>
                  <InlineAutoTextArea
                    className="learning-card-inline-textarea learning-card-preview-context-input"
                    ariaLabel={t("learning.card.context")}
                    placeholder={t("learning.card.context")}
                    value={draft.context}
                    maxLength={CARD_DEFINITION_MAX_LENGTH}
                    disabled={disabled}
                    onChange={(value) => onUpdateField("context", value)}
                  />
                </div>
              )}
            </div>
          </>
        )}
      </div>
    </section>
  );
}
