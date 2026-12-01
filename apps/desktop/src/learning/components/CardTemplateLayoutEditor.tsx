import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { useTranslation } from "react-i18next";
import { GripVertical, Lock, Plus, RotateCcw, Trash2, X } from "lucide-react";

import { DropdownField } from "../../shared/ui/DropdownField";
import { useAnimatedList } from "../../shared/hooks/use-animated-list";
import {
  AI_CARD_TEMPLATE_BLOCKS,
  BUILTIN_CARD_TYPES,
  DEFAULT_CARD_TEMPLATES,
  MAX_CUSTOM_CARD_TEMPLATES,
  cardBlockLabels,
  moveTemplateBlock,
  resolveCardTemplateSelection,
  unusedTemplateBlocks,
} from "../analysis-format";
import { useLearningAiConfiguration } from "../hooks/useLearningAiConfiguration";
import type {
  CardTemplateBaseType,
  CardTemplateBlock,
  CardTemplateLayout,
  CustomCardTemplate,
  LearningCardType,
} from "../types";

type DropZone = "front" | "back" | "pool";

interface DragState {
  block: CardTemplateBlock;
  x: number;
  y: number;
  offsetX: number;
  offsetY: number;
  width: number;
  targetZone: DropZone;
  targetIndex: number;
}

export function CardTemplateLayoutEditor({
  initialTemplateKey,
}: {
  initialTemplateKey?: string;
}) {
  const { t } = useTranslation();
  const ai = useLearningAiConfiguration();
  const [selectedKey, setSelectedKey] = useState(initialTemplateKey || "vocabulary");
  const customTabList = useAnimatedList(ai.customCardTemplates.map((item) => item.id));
  const deleteCustomRef = useRef(ai.deleteCustomCardTemplate);
  deleteCustomRef.current = ai.deleteCustomCardTemplate;

  useEffect(() => {
    if (initialTemplateKey) setSelectedKey(initialTemplateKey);
  }, [initialTemplateKey]);

  const active = resolveCardTemplateSelection(selectedKey, ai.cardTemplates, ai.customCardTemplates);
  useEffect(() => {
    if (active.selectionKey !== selectedKey) setSelectedKey(active.selectionKey);
  }, [active.selectionKey, selectedKey]);

  const builtinLabel = (cardType: LearningCardType) => t(
    cardType === "fill_blank"
      ? "learning.card.types.fillBlank"
      : cardType === "word_for_word_breakdown"
        ? "learning.card.types.wordForWordBreakdown"
        : `learning.card.types.${cardType}`,
  );

  const createCustomTemplate = () => {
    if (ai.customCardTemplates.length >= MAX_CUSTOM_CARD_TEMPLATES) return;
    const id = nextCustomTemplateId(ai.customCardTemplates);
    const index = ai.customCardTemplates.length + 1;
    const baseType: CardTemplateBaseType = active.cardType === "word_for_word_breakdown"
      ? "sentence"
      : active.cardType;
    ai.saveCustomCardTemplate({
      id,
      name: t("learning.card.templates.defaultCustomName", { index }),
      baseType,
      front: [...active.layout.front],
      back: [...active.layout.back],
    });
    setSelectedKey(`custom:${id}`);
  };

  return (
    <div className="card-template-editor">
      <div
        className="card-template-tabs"
        ref={customTabList.bindContainerRef}
        role="tablist"
        aria-label={t("learning.card.type")}
      >
        {BUILTIN_CARD_TYPES.map((cardType) => (
          <button
            key={cardType}
            type="button"
            role="tab"
            aria-selected={active.selectionKey === cardType}
            className={active.selectionKey === cardType ? "active" : ""}
            onClick={() => setSelectedKey(cardType)}
          >
            {builtinLabel(cardType)}
          </button>
        ))}
        {ai.customCardTemplates.map((custom) => {
          const key = `custom:${custom.id}`;
          const removing = customTabList.isRemoving(custom.id);
          return (
            <button
              key={key}
              ref={customTabList.bindItemRef(custom.id)}
              type="button"
              role="tab"
              disabled={removing}
              aria-selected={active.selectionKey === key}
              className={`card-template-custom-tab${active.selectionKey === key ? " active" : ""}${removing ? " is-removing" : ""}`}
              onClick={() => setSelectedKey(key)}
            >
              {custom.name}
            </button>
          );
        })}
        <button
          ref={customTabList.bindItemRef("__add__")}
          type="button"
          className="card-template-new-btn"
          disabled={ai.customCardTemplates.length >= MAX_CUSTOM_CARD_TEMPLATES}
          onClick={createCustomTemplate}
        >
          <Plus size={13} aria-hidden="true" />
          {t("learning.card.templates.newType")}
        </button>
      </div>

      <CardTemplateStage
        active={active}
        deletingCustom={active.custom ? customTabList.isRemoving(active.custom.id) : false}
        builtinLabel={builtinLabel}
        onCommitLayout={(nextLayout) => {
          if (active.custom) {
            ai.saveCustomCardTemplate({ ...active.custom, front: nextLayout.front, back: nextLayout.back });
          } else {
            ai.setCardTemplate(active.cardType, nextLayout);
          }
        }}
        onResetDefault={() => ai.resetCardTemplate(active.cardType)}
        onSaveCustom={ai.saveCustomCardTemplate}
        onDeleteCustom={(id, fallback) => {
          customTabList.scheduleRemove(id, () => {
            deleteCustomRef.current(id);
            setSelectedKey(fallback);
          });
        }}
      />
    </div>
  );
}

function CardTemplateStage({
  active,
  deletingCustom,
  builtinLabel,
  onCommitLayout,
  onResetDefault,
  onSaveCustom,
  onDeleteCustom,
}: {
  active: ReturnType<typeof resolveCardTemplateSelection>;
  deletingCustom: boolean;
  builtinLabel: (cardType: LearningCardType) => string;
  onCommitLayout: (layout: CardTemplateLayout) => void;
  onResetDefault: () => void;
  onSaveCustom: (template: CustomCardTemplate) => void;
  onDeleteCustom: (id: string, fallback: CardTemplateBaseType) => void;
}) {
  const { t } = useTranslation();
  const [nameDraft, setNameDraft] = useState(active.custom?.name ?? "");
  const [drag, setDrag] = useState<DragState | null>(null);
  const dragRef = useRef<DragState | null>(null);

  useEffect(() => {
    setNameDraft(active.custom?.name ?? "");
  }, [active.custom?.id, active.custom?.name]);

  const labels = cardBlockLabels(t);
  const unused = unusedTemplateBlocks(active.layout);
  const frontList = useAnimatedList([`__tab:${active.selectionKey}`, ...active.layout.front]);
  const backList = useAnimatedList([`__tab:${active.selectionKey}`, ...active.layout.back]);
  const poolList = useAnimatedList([`__tab:${active.selectionKey}`, ...unused]);

  useEffect(() => {
    frontList.clearPendingRemovals();
    backList.clearPendingRemovals();
    poolList.clearPendingRemovals();
  }, [active.selectionKey]);
  const isDefault = !active.custom && JSON.stringify(active.layout)
    === JSON.stringify(DEFAULT_CARD_TEMPLATES[active.cardType]);

  const commitRef = useRef(onCommitLayout);
  commitRef.current = onCommitLayout;
  const layoutRef = useRef(active.layout);
  layoutRef.current = active.layout;

  useEffect(() => () => {
    dragRef.current = null;
  }, []);

  const startDrag = (
    block: CardTemplateBlock,
    sourceZone: DropZone,
    event: ReactPointerEvent<HTMLElement>,
  ) => {
    if (event.button !== 0) return;
    if ((event.target as HTMLElement).closest("button[data-remove]")) return;
    event.preventDefault();

    const rect = event.currentTarget.getBoundingClientRect();
    const startX = event.clientX;
    const startY = event.clientY;
    const offsetX = startX - rect.left;
    const offsetY = startY - rect.top;
    const width = Math.min(rect.width, 300);
    let dragging = false;

    const cleanup = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onCancel);
    };

    const onMove = (moveEvent: PointerEvent) => {
      if (!dragging) {
        if (Math.hypot(moveEvent.clientX - startX, moveEvent.clientY - startY) < 5) return;
        dragging = true;
      }
      const hit = hitTestDropZone(moveEvent.clientX, moveEvent.clientY, sourceZone, layoutRef.current);
      const nextDrag: DragState = {
        block,
        x: moveEvent.clientX - offsetX,
        y: moveEvent.clientY - offsetY,
        offsetX,
        offsetY,
        width,
        targetZone: hit.zone,
        targetIndex: hit.index,
      };
      dragRef.current = nextDrag;
      setDrag(nextDrag);
    };

    const onUp = () => {
      cleanup();
      const finished = dragRef.current;
      dragRef.current = null;
      setDrag(null);
      if (dragging && finished) {
        let index = finished.targetIndex;
        const targetList = finished.targetZone === "front"
          ? layoutRef.current.front
          : finished.targetZone === "back"
            ? layoutRef.current.back
            : [];
        const existingIndex = targetList.indexOf(finished.block);
        if (existingIndex !== -1 && existingIndex < index) index -= 1;
        commitRef.current(moveTemplateBlock(layoutRef.current, finished.block, finished.targetZone, index));
      } else if (!dragging && sourceZone === "pool") {
        poolList.scheduleRemove(block, () => {
          commitRef.current(moveTemplateBlock(layoutRef.current, block, "back"));
        });
      }
    };

    const onCancel = () => {
      cleanup();
      dragRef.current = null;
      setDrag(null);
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onCancel);
  };

  const promptSampleKey = active.baseType === "vocabulary"
    ? "learning.card.templates.promptSamples.vocabulary"
    : active.baseType === "fill_blank"
      ? "learning.card.templates.promptSamples.fillBlank"
      : "learning.card.templates.promptSamples.sentence";

  const renderZoneBlocks = (
    zone: "front" | "back",
    blocks: readonly CardTemplateBlock[],
    list: ReturnType<typeof useAnimatedList>,
  ) => {
    const showIndicator = (index: number) => (
      drag && drag.targetZone === zone && drag.targetIndex === index
        ? <div className="card-template-drop-line" aria-hidden="true" />
        : null
    );
    return (
      <div className="card-template-block-list">
        {blocks.map((block, index) => {
          const removing = list.isRemoving(block);
          return (
            <div key={block} ref={list.bindItemRef(block)}>
              {showIndicator(index)}
              <div
                className={`card-template-block${drag?.block === block ? " is-dragging" : ""}${removing ? " is-removing" : ""}`}
                data-drop-block={block}
                onPointerDown={(event) => {
                  if (!removing) startDrag(block, zone, event);
                }}
                onDragStart={(event) => event.preventDefault()}
              >
                <div className="card-template-block-head">
                  <GripVertical size={13} className="card-template-grip" aria-hidden="true" />
                  <span className="learning-card-preview-pill">{labels[block]}</span>
                  {AI_CARD_TEMPLATE_BLOCKS.includes(block) && (
                    <span className="card-template-ai-tag">AI</span>
                  )}
                  <button
                    type="button"
                    data-remove="true"
                    disabled={removing}
                    className="card-template-remove"
                    aria-label={t("learning.card.templates.removeBlock", { block: labels[block] })}
                    onClick={() => list.scheduleRemove(block, () => {
                      commitRef.current(moveTemplateBlock(layoutRef.current, block, "pool"));
                    })}
                  >
                    <X size={12} aria-hidden="true" />
                  </button>
                </div>
                <p className="card-template-block-sample">{t(`learning.card.templates.blockSamples.${block}`)}</p>
              </div>
            </div>
          );
        })}
        {showIndicator(blocks.length)}
        {blocks.length === 0 && (
          <p className="card-template-zone-empty">
            {t(zone === "front" ? "learning.card.templates.dropFront" : "learning.card.templates.dropBack")}
          </p>
        )}
      </div>
    );
  };

  return (
    <div className="card-template-stage" data-dragging={Boolean(drag) || undefined}>
      <div key={active.custom ? "custom" : "builtin"} className="card-template-meta">
        {active.custom ? (
          <div className="card-template-custom-fields">
            <label className="learning-field">
              <span>{t("learning.card.templates.customName")}</span>
              <input
                value={nameDraft}
                maxLength={40}
                onChange={(event) => {
                  const value = event.target.value;
                  setNameDraft(value);
                  const trimmed = value.trim();
                  if (trimmed) {
                    onSaveCustom({ ...active.custom!, name: trimmed });
                  }
                }}
                onBlur={() => {
                  if (!nameDraft.trim()) setNameDraft(active.custom?.name ?? "");
                }}
              />
            </label>
            <div className="learning-field">
              <span>{t("learning.card.templates.basePrompt")}</span>
              <DropdownField
                compact
                floating
                label={t("learning.card.templates.basePrompt")}
                value={active.custom.baseType}
                options={(["vocabulary", "sentence", "fill_blank"] as const).map((type) => ({
                  value: type,
                  label: builtinLabel(type),
                }))}
                onChange={(value) => onSaveCustom({
                  ...active.custom!,
                  baseType: value as CardTemplateBaseType,
                })}
              />
            </div>
            <button
              type="button"
              disabled={deletingCustom}
              className="secondary-button card-template-delete-btn"
              onClick={() => onDeleteCustom(active.custom!.id, active.custom!.baseType)}
            >
              <Trash2 size={14} aria-hidden="true" />
              {t("learning.actions.delete")}
            </button>
          </div>
        ) : (
          <div className="card-template-builtin-bar">
            <button
              type="button"
              className="secondary-button"
              disabled={isDefault}
              onClick={onResetDefault}
            >
              <RotateCcw size={13} aria-hidden="true" />
              {t("learning.card.templates.resetDefault")}
            </button>
          </div>
        )}
      </div>

      <div
        ref={poolList.bindContainerRef}
        className={`card-template-pool${drag?.targetZone === "pool" ? " is-drop-target" : ""}`}
        data-drop-zone="pool"
      >
        <span className="card-template-pool-label">{t("learning.card.templates.availableBlocks")}</span>
        <div className="card-template-pool-chips">
          {unused.length > 0 ? unused.map((block) => {
            const removing = poolList.isRemoving(block);
            return (
              <div
                key={block}
                ref={poolList.bindItemRef(block)}
                className={`card-template-chip${drag?.block === block ? " is-dragging" : ""}${removing ? " is-removing" : ""}`}
                onPointerDown={(event) => {
                  if (!removing) startDrag(block, "pool", event);
                }}
                onDragStart={(event) => event.preventDefault()}
              >
                <GripVertical size={12} aria-hidden="true" />
                <span>{labels[block]}</span>
                {AI_CARD_TEMPLATE_BLOCKS.includes(block) && <span className="card-template-ai-tag">AI</span>}
              </div>
            );
          }) : (
            <span className="learning-inline-hint">{t("learning.card.templates.allPlaced")}</span>
          )}
        </div>
      </div>

      <div className="card-template-preview-grid">
        <section
          ref={frontList.bindContainerRef}
          className={`card-template-card${drag?.targetZone === "front" ? " is-drop-target" : ""}`}
          data-drop-zone="front"
          aria-label={t("learning.card.front")}
        >
          <header className="card-template-card-header">
            <strong>{t("learning.card.front")}</strong>
          </header>
          <div className="card-template-prompt-lock">
            <div className="card-template-prompt-label">
              <Lock size={12} aria-hidden="true" />
              <span>{t("learning.card.templates.primaryPrompt")}</span>
            </div>
            <p key={promptSampleKey}>{t(promptSampleKey)}</p>
          </div>
          {renderZoneBlocks("front", active.layout.front, frontList)}
        </section>

        <section
          ref={backList.bindContainerRef}
          className={`card-template-card${drag?.targetZone === "back" ? " is-drop-target" : ""}`}
          data-drop-zone="back"
          aria-label={t("learning.card.back")}
        >
          <header className="card-template-card-header">
            <strong>{t("learning.card.back")}</strong>
          </header>
          {renderZoneBlocks("back", active.layout.back, backList)}
        </section>
      </div>

      {drag && (
        <div
          className="card-template-drag-ghost"
          style={{ left: drag.x, top: drag.y, width: drag.width }}
          aria-hidden="true"
        >
          <GripVertical size={13} />
          <span>{labels[drag.block]}</span>
        </div>
      )}
    </div>
  );
}

function hitTestDropZone(
  clientX: number,
  clientY: number,
  fallbackZone: DropZone,
  layout: CardTemplateLayout,
): { zone: DropZone; index: number } {
  const elements = document.elementsFromPoint(clientX, clientY);
  const zoneElement = elements.find((el) => el instanceof HTMLElement && el.dataset.dropZone) as HTMLElement | undefined;
  const zone = (zoneElement?.dataset.dropZone as DropZone | undefined) ?? fallbackZone;
  if (zone !== "front" && zone !== "back") {
    return { zone: "pool", index: 0 };
  }
  const blockElements = Array.from(
    zoneElement!.querySelectorAll<HTMLElement>("[data-drop-block]"),
  );
  let index = blockElements.length;
  for (let i = 0; i < blockElements.length; i += 1) {
    const rect = blockElements[i]!.getBoundingClientRect();
    if (clientY < rect.top + rect.height / 2) {
      index = i;
      break;
    }
  }
  const maxIndex = zone === "front" ? layout.front.length : layout.back.length;
  return { zone, index: Math.min(index, maxIndex) };
}

function nextCustomTemplateId(existing: readonly CustomCardTemplate[]): string {
  const used = new Set(existing.map((item) => item.id));
  for (let n = existing.length + 1; n < 1000; n += 1) {
    const candidate = `custom_${n}`;
    if (!used.has(candidate)) return candidate;
  }
  return `custom_${Date.now().toString(36)}`;
}
