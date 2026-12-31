import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import test from "node:test";
import { build } from "esbuild";

const testDirectory = dirname(fileURLToPath(import.meta.url));
const browser = [
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  "/Applications/Chromium.app/Contents/MacOS/Chromium",
  "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
  "/usr/bin/chromium-browser",
  ...[process.env.PROGRAMFILES, process.env["PROGRAMFILES(X86)"], process.env.LOCALAPPDATA]
    .filter(Boolean)
    .flatMap((root) => [
      join(root, "Google/Chrome/Application/chrome.exe"),
      join(root, "Microsoft/Edge/Application/msedge.exe"),
    ]),
].find(existsSync);

test("virtualized LiveView bounds mounted rows for 400 subtitles and preserves prepend, focus, pinning, and selection", {
  timeout: 30000,
  skip: !browser && "Chrome or Edge is required",
}, async () => {
  const bundle = await build({
    stdin: {
      resolveDir: join(testDirectory, ".."),
      loader: "tsx",
      contents: String.raw`
        import React, { Profiler, StrictMode, useCallback, useRef, useState } from 'react';
        import { createRoot } from 'react-dom/client';
        import { flushSync } from 'react-dom';
        import i18next from 'i18next';
        import { initReactI18next } from 'react-i18next';
        import en from './src/i18n/locales/en-US.json';
        import { LiveView } from './src/subtitles/components/SubtitleViews';
        import { useLiveConversationScroll } from './src/conversations/useLiveConversationScroll';
        import { subtitleLearningKey } from './src/learning/learning';
        import './src/styles.css';
        import './src/styles/app-shell.css';

        await i18next.use(initReactI18next).init({
          lng: 'en-US',
          resources: { 'en-US': { translation: en.translation } },
        });

        const noop = async () => {};
        const makeSub = (id) => ({
          id,
          conversation_id: 'virtual-test',
          text: id % 15 === 0
            ? 'VRChat World ' + id
            : 'Subtitle message number ' + id + ' with some realistic conversational text.',
          source: id % 15 === 0 ? 'world' : id % 2 === 0 ? 'microphone' : 'speaker',
          language: 'en',
          created_at: '2026-10-31T00:00:00Z',
          started_at: null,
          ended_at: null,
          translations: id % 15 === 0 ? [] : [{
            text: 'Translated message ' + id,
            source_language: 'en',
            target_language: 'ja',
            provider: 'local',
            model: null,
            created_at: '2026-10-31T00:00:00Z',
          }],
        });

        const renderDurations = [];
        let appendLiveSubtitle, setFocused, setOpenKey, triggerLoadOlder, setSubsList, setStickHandler;

        function Harness() {
          const scrollRef = useRef(null);
          const [subs, setSubs] = useState(() => Array.from({ length: 400 }, (_, i) => makeSub(500 - i)));
          const [loadingOlder, setLoadingOlder] = useState(false);
          const [focusedSubtitleId, setFocusedSubtitleId] = useState(null);
          const [openQuickAnalysisKey, setOpenQuickAnalysisKey] = useState(null);
          const [stickHandler, setStickHandlerState] = useState(undefined);

          const quickAnalyses = openQuickAnalysisKey ? {
            [openQuickAnalysisKey]: {
              key: openQuickAnalysisKey,
              itemId: 999,
              anchorSubtitleId: 121,
              status: 'completed',
              taskType: 'sentence_analysis',
              summary: 'Pinned analysis summary',
            },
          } : undefined;

          appendLiveSubtitle = () => flushSync(() => setSubs((cur) => [makeSub(cur[0].id + 1), ...cur.slice(0, 399)]));
          setSubsList = (next) => flushSync(() => setSubs(next));
          setStickHandler = (fn) => flushSync(() => setStickHandlerState(() => fn));
          setFocused = (id) => flushSync(() => setFocusedSubtitleId(id));
          setOpenKey = (key) => flushSync(() => setOpenQuickAnalysisKey(key));

          const onLoadOlder = useCallback(async () => {
            flushSync(() => setLoadingOlder(true));
            await new Promise((r) => setTimeout(r, 20));
            flushSync(() => {
              setSubs((cur) => {
                const oldestId = cur[cur.length - 1].id;
                const older = Array.from({ length: 50 }, (_, i) => makeSub(oldestId - 1 - i));
                return [...cur, ...older];
              });
              setLoadingOlder(false);
            });
          }, []);

          triggerLoadOlder = () => document.querySelector('.conversation-load-older button').click();

          return (
            <div ref={scrollRef} className="app-scroll-region" style={{ height: 760, overflowY: 'auto', padding: 24 }}>
              <Profiler id="LiveView" onRender={(_id, phase, actualDuration) => {
                if (phase === 'update') renderDurations.push(actualDuration);
              }}>
                <LiveView
                  subtitles={subs}
                  scrollContainerRef={scrollRef}
                  running={true}
                  hasOlder={true}
                  loading={false}
                  loadingOlder={loadingOlder}
                  onLoadOlder={onLoadOlder}
                  onSelect={noop}
                  quickAnalyses={quickAnalyses}
                  openQuickAnalysisKey={openQuickAnalysisKey}
                  focusedSubtitleId={focusedSubtitleId}
                  onStickToBottom={stickHandler}
                />
              </Profiler>
            </div>
          );
        }

        let liveScrollApi, setLiveScrollFocus, setLiveScrollPage, setFocusHarnessSubs;
        function LiveScrollFocusHarness() {
          const [page, setPage] = useState('live');
          const [focusedId, setFocusedId] = useState(null);
          const [subs, setSubs] = useState(() => Array.from({ length: 60 }, (_, i) => makeSub(60 - i)));
          setLiveScrollFocus = (id) => flushSync(() => setFocusedId(id));
          setLiveScrollPage = (next) => flushSync(() => setPage(next));
          setFocusHarnessSubs = (updater) => flushSync(() => setSubs(updater));
          liveScrollApi = useLiveConversationScroll({
            page,
            activeConversationId: 'virtual-test',
            selectedConversationId: 'virtual-test',
            openedConversationId: 'virtual-test',
            loadingConversationSubtitles: false,
            focusedSubtitleId: focusedId,
          });
          return (
            <div
              ref={liveScrollApi.liveScrollRef}
              onScroll={liveScrollApi.onLiveScroll}
              data-following-live={String(liveScrollApi.followingLiveSubtitles)}
              className="app-scroll-region app-scroll-region-live live-scroll-focus-harness"
              style={{ height: 520, overflowY: 'auto', padding: 24 }}
            >
              {page === 'live' ? (
                <LiveView
                  subtitles={subs}
                  scrollContainerRef={liveScrollApi.liveScrollRef}
                  running={true}
                  hasOlder={false}
                  loading={false}
                  loadingOlder={false}
                  onLoadOlder={noop}
                  onSelect={noop}
                  focusedSubtitleId={focusedId}
                  onStickToBottom={liveScrollApi.followingLiveSubtitles ? liveScrollApi.autoScrollLiveViewToBottom : undefined}
                />
              ) : (
                <div style={{ height: 1800 }} />
              )}
            </div>
          );
        }

        const check = (cond, msg) => { if (!cond) throw new Error(msg); };
        const wait = async (pred, label) => {
          for (let i = 0; i < 100; i++) {
            if (pred()) return;
            await new Promise((r) => setTimeout(r, 20));
          }
          throw new Error('Timed out: ' + label);
        };

        try {
          flushSync(() => createRoot(document.getElementById('root')).render(<StrictMode><Harness /></StrictMode>));
          const region = document.querySelector('.app-scroll-region');
          await wait(() => document.querySelectorAll('[data-subtitle-id]').length > 0, 'initial render');

          // 1. Scroll to bottom and verify bounded mounted count
          region.scrollTop = region.scrollHeight;
          await wait(() => Boolean(document.querySelector('[data-subtitle-id="500"]')), 'bottom item 500 mounted');
          const mountedAtBottom = document.querySelectorAll('[data-subtitle-id]').length;
          check(mountedAtBottom > 0 && mountedAtBottom <= 45, 'Expected bounded mounted rows at bottom, got ' + mountedAtBottom);

          // 2. Measure render duration on 10 incoming live subtitle updates
          renderDurations.length = 0;
          for (let i = 0; i < 10; i++) {
            appendLiveSubtitle();
            await new Promise((r) => requestAnimationFrame(r));
          }
          const mountedAfterUpdates = document.querySelectorAll('[data-subtitle-id]').length;
          check(mountedAfterUpdates <= 45, 'Expected bounded mounted rows after live updates, got ' + mountedAfterUpdates);
          const avgRenderMs = Number((renderDurations.reduce((a, b) => a + b, 0) / Math.max(1, renderDurations.length)).toFixed(2));
          const maxRenderMs = Number(Math.max(0, ...renderDurations).toFixed(2));

          // 3. Pin a far-away row via openQuickAnalysisKey and verify it stays mounted when scrolled to bottom
          const pinnedSub = makeSub(121);
          setOpenKey(subtitleLearningKey(pinnedSub));
          await wait(() => Boolean(document.querySelector('[data-subtitle-id="121"]')), 'pinned row 121 mounted');
          region.scrollTop = region.scrollHeight;
          await new Promise((r) => setTimeout(r, 60));
          check(Boolean(document.querySelector('[data-subtitle-id="121"]')), 'Pinned row 121 stayed mounted while scrolled to bottom');
          setOpenKey(null);

          // 4. Focus an unmounted subtitle far above and verify two-step scroll mounts and centers it
          check(!document.querySelector('[data-subtitle-id="151"]'), 'Subtitle 151 should be unmounted before focus');
          setFocused(151);
          await wait(() => Boolean(document.querySelector('[data-subtitle-id="151"]')), 'Focused subtitle 151 mounted');
          const focusedRect = document.querySelector('[data-subtitle-id="151"]').getBoundingClientRect();
          const regionRect = region.getBoundingClientRect();
          check(focusedRect.top >= regionRect.top - 50 && focusedRect.bottom <= regionRect.bottom + 50,
            'Focused subtitle 151 should be scrolled into viewport');
          setFocused(null);

          // 5. Scroll near top, prepend 50 older items, and verify anchor row stays at same viewport offset
          region.scrollTop = 260;
          await wait(() => Boolean(document.querySelector('[data-subtitle-id="112"]')), 'top rows mounted');
          const visibleBefore = Array.from(document.querySelectorAll('[data-subtitle-id]')).find((el) => {
            const rect = el.getBoundingClientRect();
            return rect.bottom > regionRect.top;
          });
          check(Boolean(visibleBefore), 'Found visible anchor before prepend');
          const anchorId = visibleBefore.dataset.subtitleId;
          const anchorOffsetBefore = visibleBefore.getBoundingClientRect().top - regionRect.top;
          const scrollTopBefore = region.scrollTop;

          triggerLoadOlder();
          await wait(() => region.scrollTop > scrollTopBefore + 1000, 'scrollTop adjusted after prepend');
          const anchorAfter = document.querySelector('[data-subtitle-id="' + anchorId + '"]');
          check(Boolean(anchorAfter), 'Anchor subtitle ' + anchorId + ' remained mounted after prepend');
          const anchorOffsetAfter = anchorAfter.getBoundingClientRect().top - regionRect.top;
          check(Math.abs(anchorOffsetAfter - anchorOffsetBefore) <= 4,
            'Expected anchor offset to stay stable: before=' + anchorOffsetBefore + ', after=' + anchorOffsetAfter);

          // 6. Drag-box select visible bubbles, scroll far away and back, verify selection persists
          const conversation = document.querySelector('.conversation');
          const visibleBubbles = Array.from(conversation.querySelectorAll('article[data-subtitle-id] .bubble'))
            .filter((b) => {
              const r = b.getBoundingClientRect();
              return r.top >= regionRect.top && r.bottom <= regionRect.bottom;
            });
          check(visibleBubbles.length >= 2, 'Expected at least 2 visible bubbles for box selection');
          const firstBubbleRect = visibleBubbles[0].getBoundingClientRect();
          const secondBubbleRect = visibleBubbles[1].getBoundingClientRect();
          const startX = regionRect.left + 8;
          const startY = firstBubbleRect.top - 4;
          const endX = Math.max(firstBubbleRect.right, secondBubbleRect.right) + 8;
          const endY = secondBubbleRect.bottom + 4;
          conversation.setPointerCapture = () => {};
          conversation.releasePointerCapture = () => {};
          conversation.hasPointerCapture = () => false;
          conversation.dispatchEvent(new PointerEvent('pointerdown', { button: 0, pointerId: 1, clientX: startX, clientY: startY, bubbles: true }));
          conversation.dispatchEvent(new PointerEvent('pointermove', { button: 0, pointerId: 1, clientX: endX, clientY: endY, bubbles: true }));
          await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
          conversation.dispatchEvent(new PointerEvent('pointerup', { button: 0, pointerId: 1, clientX: endX, clientY: endY, bubbles: true }));
          await wait(() => conversation.querySelectorAll('article.subtitle-selected').length >= 2, 'box selection selected >=2 rows');
          const selectedIdsBeforeScroll = Array.from(conversation.querySelectorAll('article.subtitle-selected'))
            .map((el) => el.dataset.subtitleId);
          const savedScrollTop = region.scrollTop;
          region.scrollTop = region.scrollHeight;
          await wait(() => !document.querySelector('[data-subtitle-id="' + selectedIdsBeforeScroll[0] + '"]'), 'selected row scrolled off-screen');
          region.scrollTop = savedScrollTop;
          await wait(() => Boolean(document.querySelector('[data-subtitle-id="' + selectedIdsBeforeScroll[0] + '"]')), 'selected row scrolled back');
          for (const sid of selectedIdsBeforeScroll) {
            const el = document.querySelector('[data-subtitle-id="' + sid + '"]');
            check(el && el.classList.contains('subtitle-selected'), 'Selection persisted across scroll for subtitle ' + sid);
          }

          // 7. When onStickToBottom no-ops during empty -> populated reset, resync virtual window to actual scrollTop
          setStickHandler(() => {});
          region.scrollTop = 0;
          setSubsList([]);
          await wait(() => document.querySelectorAll('[data-subtitle-id]').length === 0, 'list emptied');
          setSubsList(Array.from({ length: 400 }, (_, i) => makeSub(1000 - i)));
          await wait(() => Boolean(document.querySelector('[data-subtitle-id="601"]')), 'top item 601 mounted after no-op stickToBottom');
          check(region.scrollTop === 0, 'Expected scrollTop to remain at 0 when onStickToBottom no-ops');

          // 8. Focusing a near-bottom subtitle keeps live scroll paused and clearing focus off-live preserves non-live scroll
          const focusMount = document.createElement('div');
          document.body.appendChild(focusMount);
          flushSync(() => createRoot(focusMount).render(<StrictMode><LiveScrollFocusHarness /></StrictMode>));
          const focusRegion = () => document.querySelector('.live-scroll-focus-harness');
          await wait(() => Boolean(focusRegion().querySelector('[data-subtitle-id="60"]')) && liveScrollApi.followingLiveSubtitles, 'focus harness initialized at bottom');
          await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
          setLiveScrollFocus(59);
          await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(r))));
          check(liveScrollApi.followingLiveSubtitles === false, 'Focusing a near-bottom subtitle must keep following paused');
          setLiveScrollPage('settings');
          await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
          focusRegion().scrollTop = 300;
          setLiveScrollFocus(null);
          await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
          check(focusRegion().scrollTop === 300, 'Clearing focusedSubtitleId off-live must not reset non-live scrollTop');
          setLiveScrollPage('live');
          await wait(() => Boolean(focusRegion().querySelector('[data-subtitle-id="60"]')) && liveScrollApi.followingLiveSubtitles, 'returning to live re-anchors at bottom');

          // 9. History anchoring & downward-intent guard across upward scroll, delayed translation, and 400-item front eviction
          const makeTallSub = (id, withLongTranslation = true) => ({
            id,
            conversation_id: 'virtual-test',
            text: 'Conversational utterance #' + id + ' that wraps onto multiple lines so its real rendered height significantly exceeds the 72px bubble estimate used before measurement.',
            source: id % 2 === 0 ? 'microphone' : 'speaker',
            language: 'en',
            created_at: '2026-10-31T00:00:00Z',
            started_at: null,
            ended_at: null,
            translations: withLongTranslation ? [{
              text: '这是一段多行双语延迟译文测试内容（编号 ' + id + '），用于验证虚拟列表在重新测量高度、异步插入多行译文以及 400 条上限淘汰最旧消息时，当前阅读锚点不会发生额外跳动。',
              source_language: 'en',
              target_language: 'zh-CN',
              provider: 'local',
              model: null,
              created_at: '2026-10-31T00:00:00Z',
            }] : [],
          });

          setFocusHarnessSubs(() => Array.from({ length: 400 }, (_, i) => makeTallSub(400 - i, (400 - i) <= 350 || (400 - i) > 395)));
          await wait(() => Boolean(focusRegion().querySelector('[data-subtitle-id="400"]')), '400 tall items mounted at bottom');
          const fRegion = focusRegion();
          fRegion.scrollTop = fRegion.scrollHeight;
          await new Promise((r) => setTimeout(r, 60));

          // 9a. Pause near bottom (within 48px threshold) and ensure anchor-driven scrollTop increase does NOT falsely resume following
          fRegion.dispatchEvent(new WheelEvent('wheel', { deltaY: -36, bubbles: true }));
          fRegion.scrollTop = Math.max(0, fRegion.scrollHeight - fRegion.clientHeight - 36);
          await new Promise((r) => setTimeout(r, 60));
          check(liveScrollApi.followingLiveSubtitles === false, 'Expected following to pause after upward wheel');
          const findFirstVisibleIn = (el) => {
            const topEdge = el.getBoundingClientRect().top;
            for (const row of el.querySelectorAll('[data-subtitle-id]')) {
              const rect = row.getBoundingClientRect();
              if (rect.bottom > topEdge + 4) {
                return { id: row.dataset.subtitleId, offset: rect.top - topEdge };
              }
            }
            return null;
          };
          const nearBottomAnchorBefore = findFirstVisibleIn(fRegion);
          check(Boolean(nearBottomAnchorBefore), 'Expected visible anchor near bottom');

          // Inject delayed multiline translations into mounted rows above the anchor
          setFocusHarnessSubs((cur) => cur.map((item) => (
            item.id >= 391 && item.id <= 394 ? makeTallSub(item.id, true) : item
          )));
          await new Promise((r) => setTimeout(r, 80));
          const nearBottomAnchorAfter = fRegion.querySelector('[data-subtitle-id="' + nearBottomAnchorBefore.id + '"]');
          check(Boolean(nearBottomAnchorAfter), 'Near-bottom anchor stayed mounted after delayed translation');
          const nearBottomDrift = Math.abs(
            (nearBottomAnchorAfter.getBoundingClientRect().top - fRegion.getBoundingClientRect().top) - nearBottomAnchorBefore.offset,
          );
          check(nearBottomDrift <= 1.5, 'Expected <=1.5px drift on delayed translation, got ' + nearBottomDrift);
          check(liveScrollApi.followingLiveSubtitles === false, 'Scroll anchoring must not falsely resume following near bottom');

          // 9b. Continuous upward scroll across unmeasured virtual rows must not jump or double-adjust
          check(
            getComputedStyle(fRegion).overflowAnchor === 'none',
            'Expected CSS overflow-anchor to be none on virtualized live scroll container, got ' + getComputedStyle(fRegion).overflowAnchor,
          );
          for (let step = 0; step < 18; step++) {
            const beforeStepAnchor = findFirstVisibleIn(fRegion);
            fRegion.dispatchEvent(new WheelEvent('wheel', { deltaY: -220, bubbles: true }));
            fRegion.scrollTop -= 220;
            await new Promise((r) => setTimeout(r, 40));
            const sameRow = fRegion.querySelector('[data-subtitle-id="' + beforeStepAnchor.id + '"]');
            if (sameRow) {
              const actualDelta = (sameRow.getBoundingClientRect().top - fRegion.getBoundingClientRect().top) - beforeStepAnchor.offset;
              check(Math.abs(actualDelta - 220) <= 2,
                'Upward step ' + step + ' expected ~220px visual delta without unmeasured row jump, got ' + actualDelta);
            }
          }

          // 9c. Evicting tall oldest items at 400-item cap must keep history reading anchor stable
          const evictionAnchorBefore = findFirstVisibleIn(fRegion);
          check(Boolean(evictionAnchorBefore), 'Expected visible anchor before 400-item eviction');
          for (let k = 1; k <= 3; k++) {
            setFocusHarnessSubs((cur) => [makeTallSub(400 + k, true), ...cur.slice(0, 399)]);
            await new Promise((r) => setTimeout(r, 40));
          }
          const evictionAnchorRow = fRegion.querySelector('[data-subtitle-id="' + evictionAnchorBefore.id + '"]');
          check(Boolean(evictionAnchorRow), 'Anchor stayed mounted after 400-item front eviction');
          const evictionDrift = Math.abs(
            (evictionAnchorRow.getBoundingClientRect().top - fRegion.getBoundingClientRect().top) - evictionAnchorBefore.offset,
          );
          check(evictionDrift <= 1.5, 'Expected <=1.5px drift after 400-item front eviction, got ' + evictionDrift);
          check(liveScrollApi.followingLiveSubtitles === false, 'Front eviction must keep following paused');

          // 9d. Confirmed user downward wheel back to bottom resumes following
          fRegion.dispatchEvent(new WheelEvent('wheel', { deltaY: 50000, bubbles: true }));
          fRegion.scrollTop = fRegion.scrollHeight;
          await wait(() => liveScrollApi.followingLiveSubtitles === true, 'Downward wheel to bottom resumes following');

          // 9e. Prepare heterogeneous unmeasured rows for real CDP mouseWheel upward scroll jitter check
          const makeMixedSub = (id) => ({
            id,
            conversation_id: 'virtual-test',
            text: id % 3 === 0
              ? 'Very long mixed utterance #' + id + ' that wraps across multiple lines in the chat bubble area so actual height diverges sharply from estimated height when scrolling upward.'
              : 'Short utterance #' + id,
            source: id % 2 === 0 ? 'microphone' : 'speaker',
            language: 'en',
            created_at: '2026-10-31T00:00:00Z',
            started_at: null,
            ended_at: null,
            translations: id % 3 === 0 ? [{
              text: '这是一段很长的多行翻译文本（编号 ' + id + '），用于在真实滚轮向上滚动时验证气泡区域不会出现单帧跳动或回弹抖动。',
              source_language: 'en',
              target_language: 'zh-CN',
              provider: 'local',
              model: null,
              created_at: '2026-10-31T00:00:00Z',
            }] : [],
          });
          setFocusHarnessSubs(() => Array.from({ length: 240 }, (_, i) => makeMixedSub(2000 - i)));
          await wait(() => Boolean(focusRegion().querySelector('[data-subtitle-id="2000"]')), '240 mixed items mounted at bottom');
          fRegion.scrollTop = fRegion.scrollHeight;
          await new Promise((r) => setTimeout(r, 80));

          window.__wheelJitterFrames = [];
          window.__wheelJitterActive = false;
          window.__startWheelJitterCheck = () => {
            window.__wheelJitterFrames = [];
            window.__wheelJitterActive = true;
            let lastId = null;
            let lastTop = null;
            const tick = () => {
              if (!window.__wheelJitterActive) return;
              const rect = fRegion.getBoundingClientRect();
              const rows = Array.from(fRegion.querySelectorAll('[data-subtitle-id]'));
              let tracked = lastId ? fRegion.querySelector('[data-subtitle-id="' + lastId + '"]') : null;
              let switched = false;
              if (!tracked || tracked.getBoundingClientRect().top > rect.bottom - 40 || tracked.getBoundingClientRect().bottom < rect.top + 40) {
                tracked = rows.find((r) => {
                  const b = r.getBoundingClientRect();
                  return b.top >= rect.top + 50 && b.top <= rect.bottom - 50;
                }) || rows[Math.floor(rows.length / 2)];
                switched = true;
              }
              const id = tracked?.dataset.subtitleId ?? null;
              const top = tracked ? tracked.getBoundingClientRect().top - rect.top : null;
              const dy = (!switched && lastTop !== null && top !== null) ? Number((top - lastTop).toFixed(2)) : null;
              window.__wheelJitterFrames.push({ id, top, dy, scrollTop: fRegion.scrollTop });
              lastId = id;
              lastTop = top;
              requestAnimationFrame(tick);
            };
            requestAnimationFrame(tick);
            const rect = fRegion.getBoundingClientRect();
            return { x: Math.round(rect.left + rect.width / 2), y: Math.round(rect.top + rect.height / 2) };
          };
          window.__stopWheelJitterCheck = () => {
            window.__wheelJitterActive = false;
            return window.__wheelJitterFrames;
          };

          document.getElementById('result').textContent = JSON.stringify({
            status: 'PASS',
            mountedAtBottom,
            mountedAfterUpdates,
            avgRenderMs,
            maxRenderMs,
            anchorDriftPx: Number(Math.abs(anchorOffsetAfter - anchorOffsetBefore).toFixed(2)),
            selectedCount: selectedIdsBeforeScroll.length,
          });
        } catch (error) {
          document.getElementById('result').textContent = error.stack || String(error);
        }
      `,
    },
    plugins: [{
      name: "locale-catalog-fixture",
      setup(pluginBuild) {
        pluginBuild.onResolve({ filter: /(?:i18n\/catalog|^\.\/catalog)$/ }, () => ({
          path: "locale-catalog",
          namespace: "fixture",
        }));
        pluginBuild.onLoad({ filter: /.*/, namespace: "fixture" }, () => ({
          resolveDir: join(testDirectory, ".."),
          contents: 'import en from "./src/i18n/locales/en-US.json"; export const localeCatalog = [en]; export const supportedUiLocales = ["en-US"]; export const localeResources = { "en-US": { translation: en.translation } };',
        }));
      },
    }],
    bundle: true,
    write: false,
    outfile: "test.js",
    format: "esm",
    platform: "browser",
    jsx: "automatic",
    loader: { ".md": "text" },
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });

  const directory = mkdtempSync(join(testDirectory, ".subtitle-virtual-window-browser-"));
  let browserProcess;
  let socket;
  try {
    const javascript = bundle.outputFiles.find((file) => file.path.endsWith(".js")).text;
    const stylesheet = bundle.outputFiles.find((file) => file.path.endsWith(".css")).text;
    const html = join(directory, "test.html");
    writeFileSync(
      html,
      '<!doctype html><style>' + stylesheet + '</style><div id="root"></div><pre id="result">PENDING</pre>'
      + '<script>window.addEventListener("error", e => document.getElementById("result").textContent = e.error?.stack ?? e.message)</script><script type="module">'
      + javascript.replace(/<\/script/gi, "<\\/script") + '</script>',
    );
    browserProcess = spawn(browser, [
      "--headless=new",
      "--no-sandbox",
      "--disable-gpu",
      "--no-first-run",
      "--disable-background-networking",
      "--disable-extensions",
      "--window-size=1180,760",
      "--remote-debugging-port=0",
      "--user-data-dir=" + join(directory, "profile"),
      "about:blank",
    ], { timeout: 20000, windowsHide: true });

    const endpoint = await new Promise((resolve, reject) => {
      let stderr = "";
      browserProcess.once("error", reject);
      browserProcess.once("exit", (code) => reject(new Error("Browser exited: " + code + " " + stderr)));
      browserProcess.stderr.on("data", (chunk) => {
        stderr += chunk;
        const match = stderr.match(/DevTools listening on (ws:\/\/[^\s]+)/);
        if (match) resolve(match[1]);
      });
    });

    socket = new WebSocket(endpoint);
    await new Promise((resolve, reject) => {
      socket.addEventListener("open", resolve, { once: true });
      socket.addEventListener("error", reject, { once: true });
    });

    let id = 0;
    const pending = new Map();
    socket.addEventListener("message", (event) => {
      const response = JSON.parse(event.data);
      const request = pending.get(response.id);
      if (request) {
        pending.delete(response.id);
        response.error ? request.reject(new Error(response.error.message)) : request.resolve(response.result);
      }
    });
    const send = (method, params = {}, sessionId) => new Promise((resolve, reject) => {
      const requestId = ++id;
      pending.set(requestId, { resolve, reject });
      socket.send(JSON.stringify({ id: requestId, method, params, sessionId }));
    });

    const { targetInfos } = await send("Target.getTargets");
    const page = targetInfos.find((target) => target.type === "page");
    const { sessionId } = await send("Target.attachToTarget", { targetId: page.targetId, flatten: true });
    await send("Emulation.setDeviceMetricsOverride", { width: 1180, height: 760, deviceScaleFactor: 1, mobile: false }, sessionId);
    await send("Page.navigate", { url: pathToFileURL(html).href }, sessionId);

    let outcome;
    const deadline = Date.now() + 15000;
    while (Date.now() < deadline) {
      const response = await send("Runtime.evaluate", {
        expression: "document.getElementById('result')?.textContent",
        returnByValue: true,
      }, sessionId);
      outcome = response.result?.value;
      if (outcome && outcome !== "PENDING") break;
      await new Promise((resolve) => setTimeout(resolve, 40));
    }

    let parsed;
    try {
      parsed = JSON.parse(outcome);
    } catch {
      assert.fail("Browser test failed:\n" + outcome);
    }
    assert.equal(parsed.status, "PASS");

    // Verify real mouseWheel upward scrolling across unmeasured mixed-height rows produces
    // zero backward bubble jumps (1-frame jump/snap-back jitter) on every animation frame.
    const startWheel = await send("Runtime.evaluate", {
      expression: "JSON.stringify(window.__startWheelJitterCheck())",
      returnByValue: true,
    }, sessionId);
    const point = JSON.parse(startWheel.result.value);
    for (let tick = 0; tick < 30; tick += 1) {
      await send("Input.dispatchMouseEvent", {
        type: "mouseWheel",
        x: point.x,
        y: point.y,
        deltaX: 0,
        deltaY: -120,
      }, sessionId);
      await new Promise((resolve) => setTimeout(resolve, 25));
    }
    await new Promise((resolve) => setTimeout(resolve, 160));
    const stopWheel = await send("Runtime.evaluate", {
      expression: "JSON.stringify(window.__stopWheelJitterCheck())",
      returnByValue: true,
    }, sessionId);
    const wheelFrames = JSON.parse(stopWheel.result.value);
    assert.ok(wheelFrames.length >= 10, "Expected animation frames during upward wheel scroll");
    const scrolledUp = wheelFrames[wheelFrames.length - 1].scrollTop < wheelFrames[0].scrollTop - 500;
    assert.ok(scrolledUp, "Expected real mouseWheel ticks to scroll upward through virtualized history");
    const backwardJumps = wheelFrames.filter((frame) => frame.dy !== null && frame.dy < -2);
    assert.deepEqual(
      backwardJumps,
      [],
      "Expected zero backward bubble jumps during upward wheel scroll, got: " + JSON.stringify(backwardJumps.slice(0, 5)),
    );

    await send("Browser.close");
  } finally {
    socket?.close();
    if (browserProcess?.pid && browserProcess.exitCode === null) {
      browserProcess.kill("SIGKILL");
      await new Promise((resolve) => browserProcess.exitCode !== null ? resolve() : browserProcess.once("exit", resolve));
    }
    try {
      rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    } catch {
      // Ignore transient Chrome profile lock cleanup errors on exit.
    }
  }
});
