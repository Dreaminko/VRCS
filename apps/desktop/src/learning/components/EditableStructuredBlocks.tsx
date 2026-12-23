import { useEffect, useLayoutEffect, useRef, type ReactNode, type RefObject } from "react";

import { isImeComposingEvent } from "../../shared/lib/ime";
import {
  type PreviewTextBlock,
  serializePreviewBlock,
  updatePreviewBlock,
} from "../analysis-format";
import type { LearningCardDraft } from "../types";

export interface EditingBlockState {
  field: "term" | "definition";
  index: number;
  blocks: PreviewTextBlock[];
  value: string;
}

export function groupNoteLines(lines: readonly string[]) {
  const groups: { title: string | null; items: string[] }[] = [];
  for (const line of lines) {
    if (/^(?:[-*]|•)\s+/.test(line)) {
      const cleaned = line.replace(/^(?:[-*]|•)\s+/, "");
      if (groups.length === 0) groups.push({ title: null, items: [] });
      groups[groups.length - 1]!.items.push(cleaned);
    } else {
      groups.push({ title: line, items: [] });
    }
  }
  return groups;
}

export function InlineAutoTextArea({
  value,
  ariaLabel,
  placeholder,
  maxLength,
  disabled,
  autoFocus,
  className,
  textRef,
  onFocus,
  onChange,
  onBlur,
}: {
  value: string;
  ariaLabel: string;
  placeholder: string;
  maxLength?: number;
  disabled: boolean;
  autoFocus?: boolean;
  className: string;
  textRef?: RefObject<HTMLTextAreaElement | null>;
  onFocus?: () => void;
  onChange: (value: string) => void;
  onBlur?: () => void;
}) {
  const innerRef = useRef<HTMLTextAreaElement | null>(null);

  const syncHeight = () => {
    const element = innerRef.current;
    if (!element || element.offsetParent === null) return;
    element.style.height = "auto";
    if (element.scrollHeight > 0) {
      element.style.height = `${element.scrollHeight + (element.offsetHeight - element.clientHeight)}px`;
    }
  };

  useLayoutEffect(syncHeight, [value, className]);

  useEffect(() => {
    const element = innerRef.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(syncHeight);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  return (
    <textarea
      ref={(node) => {
        innerRef.current = node;
        if (textRef) textRef.current = node;
      }}
      className={className}
      rows={1}
      aria-label={ariaLabel}
      placeholder={placeholder}
      value={value}
      maxLength={maxLength}
      disabled={disabled}
      autoFocus={autoFocus}
      onFocus={onFocus}
      onChange={(event) => onChange(event.target.value)}
      onBlur={onBlur}
      onKeyDown={(event) => {
        if (isImeComposingEvent(event)) return;
        if (event.key === "Escape") {
          event.preventDefault();
          event.currentTarget.blur();
        }
      }}
    />
  );
}

export function EditableStructuredBlocks({
  field,
  startIndex,
  onlyIndex,
  excludeIndex = -1,
  blocks,
  fallbackLabel,
  className,
  maxLength,
  disabled,
  editingBlock,
  activeBlockTextRef,
  onEditingBlockChange,
  onUpdateField,
}: {
  field: "term" | "definition";
  startIndex: number;
  onlyIndex?: number;
  excludeIndex?: number;
  blocks: readonly PreviewTextBlock[];
  fallbackLabel: string;
  className: string;
  maxLength: number;
  disabled: boolean;
  editingBlock: EditingBlockState | null;
  activeBlockTextRef: RefObject<HTMLTextAreaElement | null>;
  onEditingBlockChange: (next: EditingBlockState | null) => void;
  onUpdateField: <Key extends keyof LearningCardDraft>(key: Key, value: LearningCardDraft[Key]) => void;
}) {
  const indexedBlocks = blocks
    .map((block, index) => ({ block, index }))
    .filter(({ index }) => index >= startIndex && index !== excludeIndex && (onlyIndex === undefined || index === onlyIndex));
  if (!indexedBlocks.length) return null;

  const openBlock = (index: number, block: PreviewTextBlock) => {
    if (disabled) return;
    onEditingBlockChange({
      field,
      index,
      blocks: [...blocks],
      value: block.body,
    });
  };

  return (
    <div className={`learning-card-preview-blocks ${className}`}>
      {indexedBlocks.map(({ block, index }) => {
        const isEditing = editingBlock?.field === field && editingBlock.index === index;
        const contentLines = block.body.split("\n").map((line) => line.trim()).filter(Boolean);
        const isNumbered = contentLines.length > 0 && contentLines.every((line) => /^\d+[.)、]\s*/.test(line));
        const isBulleted = !isNumbered && contentLines.length > 0 && contentLines.every((line) => /^(?:[-*]|•)\s+/.test(line));
        const hasMixedBullets = !isNumbered && !isBulleted && contentLines.some((line) => /^(?:[-*]|•)\s+/.test(line));

        let editControl: ReactNode = null;
        if (isEditing) {
          const otherLength = editingBlock.blocks.reduce(
            (sum, entry, i) => (i === index ? sum : sum + serializePreviewBlock(entry).length),
            0,
          );
          const headingOverhead = block.heading ? block.heading.length + 3 : 0;
          const maxBlockLength = Math.max(
            0,
            maxLength - otherLength - editingBlock.blocks.length * 2 - headingOverhead,
          );
          editControl = (
            <InlineAutoTextArea
              textRef={activeBlockTextRef}
              className="learning-card-inline-textarea learning-card-preview-definition-input"
              ariaLabel={block.heading ?? fallbackLabel}
              placeholder={block.heading ?? fallbackLabel}
              value={editingBlock.value}
              maxLength={maxBlockLength}
              disabled={disabled}
              autoFocus
              onChange={(nextValue) => {
                onEditingBlockChange({ ...editingBlock, value: nextValue });
                onUpdateField(field, updatePreviewBlock(editingBlock.blocks, index, nextValue));
              }}
              onBlur={() => {
                if (editingBlock?.field === field && editingBlock.index === index) {
                  onEditingBlockChange(null);
                }
              }}
            />
          );
        } else if (contentLines.length > 0) {
          editControl = (
            <div
              className="learning-card-editable-text"
              role={disabled ? undefined : "button"}
              tabIndex={disabled ? -1 : 0}
              aria-label={block.heading ?? fallbackLabel}
              onMouseDown={(event) => {
                if (disabled || !editingBlock) return;
                event.preventDefault();
                openBlock(index, block);
              }}
              onClick={() => openBlock(index, block)}
              onKeyDown={(event) => {
                if (!disabled && (event.key === "Enter" || event.key === " ")) {
                  event.preventDefault();
                  openBlock(index, block);
                }
              }}
            >
              {isNumbered ? (
                <ol>{contentLines.map((line, i) => <li key={i}>{line.replace(/^\d+[.)、]\s*/, "")}</li>)}</ol>
              ) : isBulleted ? (
                <ul>{contentLines.map((line, i) => <li key={i}>{line.replace(/^(?:[-*]|•)\s+/, "")}</li>)}</ul>
              ) : hasMixedBullets ? (
                <div className="learning-card-note-groups">
                  {groupNoteLines(contentLines).map((group, groupIdx) => (
                    <div key={groupIdx} className="learning-card-note-group">
                      {group.title && <strong>{group.title}</strong>}
                      {group.items.length > 0 && (
                        <ul>{group.items.map((itemLine, itemIdx) => <li key={itemIdx}>{itemLine}</li>)}</ul>
                      )}
                    </div>
                  ))}
                </div>
              ) : (
                <p>{contentLines.join("\n")}</p>
              )}
            </div>
          );
        }

        return (
          <div key={index} className="learning-card-preview-block">
            {block.heading && <span className="learning-card-preview-pill">{block.heading}</span>}
            {editControl}
          </div>
        );
      })}
    </div>
  );
}
