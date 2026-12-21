import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import test from "node:test";
import { build } from "esbuild";

const testDirectory = dirname(fileURLToPath(import.meta.url));
const browser = [process.env.PROGRAMFILES, process.env["PROGRAMFILES(X86)"], process.env.LOCALAPPDATA]
  .filter(Boolean).flatMap(root => [
    join(root, "Google/Chrome/Application/chrome.exe"),
    join(root, "Microsoft/Edge/Application/msedge.exe"),
  ]).find(existsSync);
const crossPlatformBrowser = [
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
  "/usr/bin/chromium-browser",
  browser,
].filter(Boolean).find(existsSync);

const scenarios = [
  { width: 1200, height: 800, scale: 100, locale: "zh-CN", theme: "light", view: "study", capture: "controls" },
  { width: 860, height: 620, scale: 100, locale: "en-US", theme: "dark", view: "card", capture: "controls" },
  { width: 1200, height: 800, scale: 150, locale: "zh-CN", theme: "dark", view: "study", capture: "segments" },
  { width: 860, height: 620, scale: 150, locale: "en-US", theme: "light", view: "card", capture: "examples" },
];

for (const scenario of scenarios) {
  const name = `${scenario.width}x${scenario.height}-${scenario.scale}-${scenario.theme}`;
  test(`learning workspace scrolls independently and retains edits at ${name}`, {
    timeout: 45000, skip: !browser && "No installed Chrome or Edge executable was found.",
  }, async () => {
    const bundle = await build({
      stdin: { resolveDir: join(testDirectory, ".."), loader: "tsx", contents: `
        import React, { useRef, useState } from 'react';
        import { createRoot } from 'react-dom/client';
        import i18next from 'i18next';
        import { initReactI18next } from 'react-i18next';
        import en from './src/i18n/locales/en-US.json';
        import zh from './src/i18n/locales/zh-CN.json';
        import './src/styles.css';
        import './src/styles/app-shell.css';
        import { LearningWorkspace } from './src/learning/components/LearningWorkspace';
        import { BottomDock } from './src/shell/BottomDock';
        import { updateLearningItemEdits } from './src/learning/learning-edits';
        import { applyInterfaceScale } from './src/shared/interface-scale';
        import { updateReducedMotionPreference } from './src/shared/app-motion';
        await i18next.use(initReactI18next).init({ lng: '${scenario.locale}', resources: {
          'en-US': { translation: en.translation }, 'zh-CN': { translation: zh.translation },
        } });
        document.documentElement.lang = '${scenario.locale}';
        document.documentElement.dataset.theme = '${scenario.theme}';
        await applyInterfaceScale(${scenario.scale});
        // Let focus callbacks run while Chromium advances its virtual clock.
        window.requestAnimationFrame = callback => setTimeout(() => callback(performance.now()), 16);
        window.cancelAnimationFrame = id => clearTimeout(id);
        const t = key => i18next.t(key);
        const noop = () => {};
        const analysis = { task_type: 'sentence_analysis', summary: '相手を誘うときの、やわらかい表現です。',
          current_meaning: '要不要一起去喝杯茶？', reading: 'いっしょにおちゃでものみませんか', base_form: '飲む',
          part_of_speech: '動詞', register: '丁寧', segments: [{ text: '飲みませんか', role: '誘い', explanation: '丁寧な誘いの表現。' }],
          grammar_points: [{ form: 'でも', meaning: 'など', note: '例を示す表現。' }], uncertainties: ['相手との関係は文脈から判断します。'],
          memory_tip: '否定疑問の形で、相手に選択の余地を残します。', examples: [{ source: '映画でも見ませんか。', translation: '要不要看场电影？' }],
          confidence: 'high', provider: 'Local service', model: 'study-model', prompt_version: 'v1' };
        const initialItems = Array.from({ length: 80 }, (_, index) => ({
          id: index + 1, kind: index === 1 ? 'word' : index === 2 ? 'excerpt' : 'sentence', status: index === 0 ? 'card_draft' : 'collected',
          source_text: '一緒にお茶でも飲みませんか。', working_text: '一緒にお茶でも飲みませんか。',
          selected_text: index === 1 ? 'お茶' : null, source_translation: index === 2 ? null : '要不要一起去喝杯茶？', source_language: 'ja', source_subtitle_ids: [],
          dictionary_entries: index === 2 ? [] : [{ term: 'お茶', reading: 'おちゃ', definition: '茶；茶水', dictionary: 'Sample dictionary' },
            { term: 'お茶', reading: 'おちゃ', definition: 'Tea', dictionary: 'Another dictionary' }],
          analysis: index === 0 ? analysis : null, analysis_stale: false, draft_stale: index === 0,
          draft: index === 0 ? { card_type: 'sentence', term: '一緒にお茶でも飲みませんか。', definition: '要不要一起去喝杯茶？', context: '休憩時間の会話', reading: '', language: 'ja', dictionary: '' } : null,
          anki_note_id: null, anki_sync_pending: false, created_at: '2026-10-18T08:00:00Z', updated_at: '2026-10-18T08:00:00Z',
        }));
        const subtitles = initialItems.slice(0, 30).map(item => ({ id: item.id, text: item.source_text,
          language: 'ja', source: 'speaker', created_at: item.created_at, translations: [{ text: item.source_translation }] }));
        window.calls = [];
        window.aiRequests = [];
        function App() {
          const [items, setItems] = useState(initialItems);
          const itemsRef = useRef(items);
          const [itemEdits, setEdits] = useState({});
          const [selectedId, setSelectedId] = useState(null);
          const [statusFilter, setStatusFilter] = useState('all');
          const [aiConfigured, setAiConfigured] = useState(false);
          const [busyByItem, setBusyByItem] = useState({});
          window.configureAi = () => setAiConfigured(true);
          const patch = (id, values) => {
            const next = { ...itemsRef.current.find(item => item.id === id), ...values };
            itemsRef.current = itemsRef.current.map(item => item.id === id ? next : item);
            setItems(itemsRef.current);
            return next;
          };
          const workspace = { items: statusFilter === 'all' ? items : items.filter(item => item.status === statusFilter),
            selectedId, setSelectedId, statusFilter, setStatusFilter, itemEdits,
            editItem: (id, values) => setEdits(current => updateLearningItemEdits(current, id, values)),
            loading: false, loadingMore: false, hasMore: true, loadMore: async () => {}, error: '', itemErrors: {}, busyByItem,
            locale: '${scenario.locale}', isItemBusy: id => Boolean(busyByItem[id]), isCollecting: () => false, isCaptured: () => false,
            preferences: { profileId: aiConfigured ? 'local' : '', model: aiConfigured ? 'study-model' : '' },
            updateWorkingText: async (id, working_text) => {
              window.calls.push('text'); return patch(id, { working_text, draft_stale: true, analysis_stale: true });
            },
            translateItem: async (id, options) => {
              window.calls.push('translate');
              return patch(id, {
                source_translation: 'translated:' + (options?.targetLanguage ?? 'en'),
                source_translation_language: options?.targetLanguage ?? 'en',
              });
            },
            saveDraft: async (id, draft) => {
              window.calls.push('save'); return patch(id, { draft, draft_stale: false, status: 'card_draft' });
            },
            generateDraft: async (id, card_type) => {
              const item = itemsRef.current.find(item => item.id === id);
              window.calls.push('generate'); return patch(id, { draft: { ...initialItems[0].draft, card_type,
                term: item.working_text, definition: item.source_translation ?? item.dictionary_entries[0]?.definition ?? '' }, draft_stale: false });
            },
            exportItem: async id => {
              window.calls.push('export'); return patch(id, { anki_note_id: 123, anki_sync_pending: false, status: 'exported' });
            },
            collectSubtitle: async () => { setSelectedId(1); return itemsRef.current[0]; },
            collectSubtitles: async () => { setSelectedId(1); return itemsRef.current[0]; },
            analyze: async (id, task_type, focus) => {
              window.calls.push('analysis');
              window.aiRequests.push({ id, task_type, focus, working_text: itemsRef.current.find(item => item.id === id).working_text });
              setBusyByItem({ [id]: 'analysis' });
              await new Promise(resolve => { window.finishAnalysis = resolve; });
              const updated = patch(id, { analysis: { ...analysis, task_type }, analysis_stale: false });
              setBusyByItem({});
              return updated;
            }, archiveItem: noop, restoreItem: noop, deleteItem: noop,
          };
          return <div className="app-shell"><div className="window-chrome" /><div className="app-body">
            <div className="app-scroll-region"><main className="workspace workspace-learning">
              <LearningWorkspace workspace={workspace} ankiEnabled ankiAvailable conversation={{ title: 'Japanese conversation', startedAt: initialItems[0].created_at }}
                onOpenAiSettings={() => { window.settingsOpened = true; }}
                subtitles={subtitles} onSelect={async () => {}} hasOlder loading={false} loadingOlder={false} onLoadOlder={async () => {}} />
            </main></div></div>
            <BottomDock learningAvailable chatboxAvailable page="learning" running={false} captureDisabled={false} chatboxOpen={false} chatboxDisabled={false}
              chatboxButtonRef={null} onPageChange={noop} onCompact={noop} onChatbox={noop} onCapture={noop} onVision={noop} />
          </div>;
        }
        createRoot(document.getElementById('root')).render(<App />);
        const settle = () => new Promise(resolve => setTimeout(resolve, 40));
        const check = (condition, message) => { if (!condition) throw new Error(message); };
        const rect = element => element.getBoundingClientRect();
        const visible = element => Boolean(element && rect(element).width && rect(element).height);
        const button = key => [...document.querySelectorAll('button')].find(element => visible(element) && element.textContent.trim() === t(key));
        const field = key => [...document.querySelectorAll('label.learning-field')].find(element => element.querySelector('span')?.textContent === t(key))?.querySelector('input,textarea');
        const click = async element => { check(Boolean(element), 'Expected control exists'); element.click(); await settle(); };
        const input = async (element, value) => {
          Object.getOwnPropertyDescriptor(Object.getPrototypeOf(element), 'value').set.call(element, value);
          element.dispatchEvent(new Event('input', { bubbles: true })); await settle();
        };
        try {
          await settle(); await settle();
          const outer = document.querySelector('.app-scroll-region');
          const list = document.querySelector('.learning-item-list');
          const detailPane = document.querySelector('.learning-detail-pane');
          const detail = () => detailPane.querySelector('.learning-detail-scroll');
          const generationMotion = () => detailPane.querySelector('.learning-card-section').getAnimations()
            .find(animation => !(animation instanceof CSSAnimation) && !(animation instanceof CSSTransition) && animation.playState !== 'finished');
          const inbox = document.querySelector('.learning-inbox');
          const dock = document.querySelector('.bottom-dock');
          const compact = !visible(detailPane);
          check(Math.abs(rect(inbox).bottom - innerHeight) < 40 * ${scenario.scale / 100}, 'Inbox fills the window below the heading');
          check(rect(inbox).bottom > rect(dock).top, 'Bottom capsule floats above the workspace');
          check(outer.scrollHeight <= outer.clientHeight + 1, 'The page does not grow with the inbox');
          check(list.scrollHeight > list.clientHeight, 'Long inbox has its own scrolling list');
          list.scrollTop = 240; await settle();
          check(list.scrollTop > 200 && outer.scrollTop === 0, 'Scrolling the inbox does not scroll the page');
          await click(list.querySelector('button'));
          check(visible(detailPane), 'Selecting an item opens its details');
          check(visible(document.querySelector('.learning-back-button')) === compact, 'The back button is only shown in the compact layout');
          if (compact) check(!visible(list) && document.activeElement === detailPane, 'Compact details replace the queue and receive keyboard focus');
          check(Math.abs(rect(detail()).top - rect(document.querySelector('.learning-detail-header')).bottom) <= 1, 'The detail scroll area starts below the fixed title and navigation');
          check(!document.querySelector('.learning-copy-section textarea'), 'Working text starts in reading mode');
          check(![...document.querySelectorAll('.learning-copy-section summary')].some(element => element.textContent.includes(t('learning.detail.viewSource'))), 'Unchanged original is not repeated');
          check(document.querySelector('.learning-analysis > :first-child').textContent.includes(t('learning.analysis.currentMeaning')), 'Meaning in context appears before the analysis summary');
          const analysisResult = document.querySelector('.learning-analysis');
          for (const key of ['segments', 'grammarPoints', 'examples']) {
            const section = [...analysisResult.querySelectorAll('section')].find(element => element.querySelector('h4')?.textContent === t('learning.analysis.' + key));
            check(visible(section) && !section.closest('details:not([open])'), key + ' can be read without opening a disclosure');
          }
          check(analysisResult.querySelector('.learning-analysis-examples li').children.length === 2, 'An example and its translation occupy separate lines');
          check(rect(document.querySelector('.learning-focus-actions')).bottom < rect(analysisResult).top, 'Follow-up actions appear before the long analysis result');
          const detailTabs = document.querySelector('.learning-detail-navigation .learning-tabs');
          getComputedStyle(detailTabs, '::before').transform;
          await click(button('learning.detail.card'));
          const selectionMotion = detailTabs.getAnimations({ subtree: true })
            .find(animation => animation instanceof CSSTransition && animation.transitionProperty === 'transform');
          check(Boolean(selectionMotion), 'The selected tab slides between study and card');
          selectionMotion.pause();
          selectionMotion.currentTime = Number(selectionMotion.effect.getTiming().duration) / 4;
          const indicator = getComputedStyle(detailTabs, '::before');
          const slideOffset = new DOMMatrixReadOnly(indicator.transform).m41;
          check(slideOffset > 0 && slideOffset < parseFloat(indicator.width), 'The tab indicator renders an intermediate position');
          selectionMotion.finish();
          check(!button('learning.card.save') && !button('learning.card.export').disabled, 'A stale draft can be reviewed and exported directly without a separate save button');
          await click(button('learning.detail.study'));
          await click(button('learning.detail.edit'));
          await input(document.querySelector('.learning-copy-section textarea'), 'Edited text kept across views');
          check(document.querySelector('.learning-copy-section .learning-disclosure summary')?.textContent.includes(t('learning.detail.viewSource')), 'Corrections reveal the collected original for comparison');
          await click(button('learning.detail.card'));
          let exportButton = button('learning.card.export');
          check(!exportButton.disabled, 'Stale drafts can be exported directly after review');
          await click(button('learning.card.back'));
          await click(document.querySelector('.learning-card-editable-block[aria-label="' + t('learning.card.definition') + '"]'));
          const editDefInput = document.querySelector('textarea[aria-label="' + t('learning.card.definition') + '"]');
          await input(editDefInput, 'Edited definition');
          editDefInput.blur(); await settle();
          check(document.querySelector('.learning-card-preview-definition').textContent === 'Edited definition', 'Preview follows the draft fields');
          await click(button('learning.detail.study'));
          check(document.querySelector('.learning-copy-section textarea').value === 'Edited text kept across views', 'Changing views preserves working text');
          detail().scrollTop = 160;
          // Virtual time coalesces native scroll events until after the test steps.
          detail().dispatchEvent(new Event('scroll'));
          await settle();
          const studyScroll = detail().scrollTop;
          if (compact) await click(button('learning.inbox.title'));
          check(list.scrollTop > 200, 'Returning to the queue preserves list position');
          await click(list.querySelectorAll('button')[1]);
          if (compact) await click(button('learning.inbox.title'));
          await click(list.querySelector('button'));
          check(document.querySelector('.learning-copy-section textarea').value === 'Edited text kept across views', 'Changing items preserves text edits');
          check(Math.abs(detail().scrollTop - studyScroll) <= 1, 'Changing items restores the detail scroll position: ' + detail().scrollTop + ' vs ' + studyScroll);
          await click(button('learning.detail.card'));
          await click(button('learning.card.back'));
          check(document.querySelector('.learning-card-preview-definition').textContent === 'Edited definition', 'Changing items preserves card edits');
          await click(button('learning.detail.study'));
          await click(button('learning.card.openDraft'));
          await click(button('learning.card.back'));
          check(document.querySelector('.learning-card-preview-definition').textContent === 'Edited definition' && window.calls.length === 0, 'Opening an existing card preserves unsaved edits without regeneration');
          exportButton = button('learning.card.export');
          check(!exportButton.disabled, 'Edited draft is ready for direct export');
          await click(exportButton);
          check(window.calls.join(',') === 'text,save,export', 'Exporting a reviewed draft saves changed working text and draft before exporting');
          check(button('learning.card.exported')?.disabled, 'Exported card shows its saved export state');
          check(!document.querySelector('.learning-workspace-header'), 'The workspace renders without the summary header');
          if (compact) await click(button('learning.inbox.title'));
          await click(button('learning.materials.title'));
          const materials = document.querySelector('.learning-material-surface');
          const materialsScroll = materials.querySelector('.learning-material-scroll');
          const search = materials.querySelector('input[type=search]');
          await input(search, '一緒');
          materialsScroll.scrollTop = 200; await settle();
          await click(button('learning.inbox.back'));
          await click(button('learning.materials.title'));
          check(search.value === '一緒' && materialsScroll.scrollTop >= 190, 'Source filters and scroll survive returning to the inbox');
          await click(materials.querySelector('.learning-add-action'));
          await click(button('learning.materials.openCollected'));
          check(visible(detailPane), 'Collection feedback opens the collected item');
          if (compact) await click(button('learning.inbox.title'));
          await click(list.querySelectorAll('button')[1]);
          await click(button('learning.detail.study'));
          check(document.querySelector('.learning-word-reading').textContent === 'おちゃ', 'A word shows its reading next to the title');
          check(document.querySelector('.learning-copy-section > :first-child').textContent.includes('茶；茶水'), 'The main dictionary definition appears before the context');
          check(document.querySelector('.learning-dictionary-meaning').textContent.includes('Sample dictionary'), 'The main definition identifies its source');
          check(document.querySelector('.learning-reading-text mark').textContent === 'お茶', 'The target word is highlighted in context');
          check(!document.querySelector('.learning-dictionary-snapshot').open, 'Additional dictionary definitions start collapsed');
          check(document.querySelector('.learning-task-actions .dropdown-trigger').textContent.includes(t('learning.ai.tasks.contextual_word_explanation')) && button('learning.ai.analyze')?.disabled, 'The word analysis type is directly visible and analysis requires AI configuration');
          await click(button('learning.ai.openSettings'));
          check(window.settingsOpened, 'Missing AI configuration provides a learning settings entry');
          await click(button('learning.detail.edit'));
          await input(document.querySelector('.learning-copy-section textarea'), 'お茶を飲みませんか。');
          check(!button('learning.card.saveAndCreate').disabled, 'A card can be created from study without AI configuration');
          const beforeCreate = window.calls.length;
          await click(button('learning.card.saveAndCreate'));
          check(window.calls.slice(beforeCreate).join(',') === 'text,generate', 'Creating a card saves corrected text before generating');
          check(button('learning.detail.card').getAttribute('aria-pressed') === 'true', 'Creating from study opens the card view');
          check(Boolean(document.querySelector('.learning-card-preview')), 'Generation produces an editable card preview');
          const pop = generationMotion();
          check(Boolean(pop), 'Creating from study animates the generated card');
          const card = document.querySelector('.learning-card-section');
          pop.pause();
          pop.currentTime = Number(pop.effect.getTiming().duration) * 0.1;
          check(new DOMMatrixReadOnly(getComputedStyle(card).transform).a < 1 && Number(getComputedStyle(card).opacity) < 1, 'A generated card begins with a smaller, fading surface');
          pop.currentTime = Number(pop.effect.getTiming().duration) * 0.7;
          check(new DOMMatrixReadOnly(getComputedStyle(card).transform).a > 1, 'The card slightly overshoots before settling');
          pop.finish();
          await click(button('learning.card.back'));
          await click(button('learning.card.regenerate'));
          const regeneratedPop = generationMotion();
          check(Boolean(regeneratedPop) && regeneratedPop !== pop, 'Regeneration replays the entrance motion');
          check(Boolean(document.querySelector('.learning-card-preview-definition')), 'Regeneration keeps the selected preview side');
          regeneratedPop.finish();
          await click(document.querySelector('.learning-card-editable-block[aria-label="' + t('learning.card.definition') + '"]'));
          const refinedInput = document.querySelector('textarea[aria-label="' + t('learning.card.definition') + '"]');
          await input(refinedInput, 'A refined definition');
          refinedInput.blur(); await settle();
          check(!generationMotion(), 'Editing a card does not replay its entrance');
          updateReducedMotionPreference(true);
          await click(button('learning.card.regenerate'));
          check(!generationMotion(), 'Reduced motion skips the card pop');
          check(parseFloat(getComputedStyle(document.querySelector('.learning-detail-navigation .learning-tabs'), '::before').transitionDuration) < 0.001, 'Reduced motion also settles the tab indicator');
          updateReducedMotionPreference(false);
          if (compact) await click(button('learning.inbox.title'));
          await click(list.querySelectorAll('button')[2]);
          await click(button('learning.detail.study'));
          check(document.querySelector('.learning-task-actions .dropdown-trigger').textContent.includes(t('learning.ai.tasks.session_review')) && button('learning.ai.analyze')?.disabled, 'An excerpt offers a conversation review');
          await click(button('learning.detail.card'));
          await click(button('learning.card.generate'));
          check(Boolean(generationMotion()), 'Generating inside the card view also animates the card');
          await click(button('learning.card.back'));
          const emptyDefInput = document.querySelector('textarea[aria-label="' + t('learning.card.definition') + '"]');
          check(emptyDefInput.value === '' && button('learning.card.export').disabled, 'Missing meaning remains empty and blocks export');
          await input(emptyDefInput, 'A translation supplied by the learner');
          emptyDefInput.blur(); await settle();
          check(!button('learning.card.export').disabled, 'An incomplete card can be completed and exported directly');
          if (compact) await click(button('learning.inbox.title'));
          await click(list.querySelector('button'));
          await click(button('learning.detail.${scenario.view}'));
          detail().scrollTop = 0; await settle();
          check(outer.scrollHeight <= outer.clientHeight + 1 && outer.scrollTop === 0, 'Editing and switching views do not extend the page');
          check(document.documentElement.scrollWidth <= innerWidth + 1, 'Workspace does not overflow horizontally');
          const headerTop = rect(document.querySelector('.learning-detail-header')).top;
          detail().scrollTop = detail().scrollHeight;
          await settle();
          check(Math.abs(rect(document.querySelector('.learning-detail-header')).top - headerTop) <= 1, 'Detail navigation stays fixed while its content scrolls');
          check(Math.abs(rect(detail()).top - rect(document.querySelector('.learning-detail-header')).bottom) <= 1, 'The scrollbar remains confined to the work area');
          check(rect(document.querySelector('.learning-detail-view:not([hidden])').lastElementChild).bottom < rect(dock).top, 'The final detail content scrolls clear of the capsule');
          if (compact) await click(button('learning.inbox.title'));
          list.scrollTop = list.scrollHeight;
          await settle();
          check(rect(list.querySelector('.learning-inbox-pagination')).bottom < rect(dock).top, 'The final queue action scrolls clear of the capsule');
          list.scrollTop = 0;
          await settle();
          if (compact) await click(list.querySelector('button'));
          await click(button('learning.detail.study'));
          window.configureAi(); await settle();
          const chooseTask = async task => {
            const trigger = document.querySelector('.learning-task-actions .dropdown-trigger');
            trigger.scrollIntoView({ block: 'center' }); await settle();
            await click(trigger);
            const option = [...document.querySelectorAll('[role=option]')].find(element => visible(element) && element.textContent.trim() === t('learning.ai.tasks.' + task));
            await click(option);
          };
          const beforeModeChange = window.calls.length;
          await chooseTask('contextual_word_explanation');
          check(window.calls.length === beforeModeChange && visible(document.querySelector('.learning-analysis')), 'Choosing an analysis type keeps the current result and does not send a request');
          check(!button('learning.ai.analyze').querySelector('svg'), 'The analysis action uses a plain text label before loading');
          if (!document.querySelector('.learning-copy-section textarea')) await click(button('learning.detail.edit'));
          const correctedText = '一緒に温かいお茶でも飲みませんか。';
          await input(document.querySelector('.learning-copy-section textarea'), correctedText);
          const beforeAnalysis = window.calls.length;
          await click(button('learning.ai.saveAndAnalyze'));
          check(window.calls.slice(beforeAnalysis).join(',') === 'text,analysis', 'Analysis saves corrected text before sending the request');
          check(!document.querySelector('.learning-copy-section textarea'), 'Saving and analyzing closes the text editor');
          check(window.aiRequests.at(-1).working_text === correctedText && window.aiRequests.at(-1).task_type === 'contextual_word_explanation', 'The request uses the selected task and corrected text');
          check(button('learning.ai.analyzing')?.disabled && document.querySelector('.learning-task-actions .dropdown-trigger').disabled && [...document.querySelectorAll('.learning-focus-actions button')].every(element => element.disabled), 'Analysis controls prevent duplicate requests while loading');
          check(document.querySelector('.learning-ai-section [role=status]').textContent === t('learning.ai.analyzing') && visible(document.querySelector('.learning-analysis')), 'Analysis reports progress while retaining the current result');
          window.finishAnalysis(); await settle();
          check(!button('learning.ai.reanalyze')?.disabled && !document.querySelector('.learning-ai-section [role=status]'), 'Completed analysis restores the action and clears stale feedback');
          await chooseTask('sentence_analysis');
          await click(button('learning.ai.focus.examples'));
          check(window.aiRequests.at(-1).task_type === 'contextual_word_explanation' && window.aiRequests.at(-1).focus === 'examples', 'Follow-up actions use the displayed analysis type');
          window.finishAnalysis(); await settle();
          const captureTarget = document.querySelector('${scenario.capture === "segments" ? ".learning-analysis-segments" : scenario.capture === "examples" ? ".learning-analysis-examples" : ".learning-ai-section"}');
          detail().scrollTop += rect(captureTarget).top - rect(detail()).top - 12;
          await settle();
          check(detail().scrollWidth <= detail().clientWidth + 1 && document.documentElement.scrollWidth <= innerWidth + 1, 'Expanded analysis remains inside the work area at this width and scale');
          document.getElementById('result').textContent = 'PASS';
        } catch (error) { document.getElementById('result').textContent = 'FAIL: ' + error.message; }
      ` },
      bundle: true, write: false, outfile: 'learning-workspace-test.js', format: 'esm', platform: 'browser', jsx: 'automatic',
      define: { 'import.meta.env.VITE_VRCS_SESSION_TOKEN': '""' },
    });
    const directory = mkdtempSync(join(testDirectory, '.learning-workspace-browser-'));
    try {
      const javascript = bundle.outputFiles.find(file => file.path.endsWith('.js')).text;
      const stylesheet = bundle.outputFiles.find(file => file.path.endsWith('.css')).text;
      const errorCapture = '<script>const result = document.getElementById("result"); window.addEventListener("error", event => result.textContent = "FAIL: " + event.message); window.addEventListener("unhandledrejection", event => result.textContent = "FAIL: " + String(event.reason)); new MutationObserver(() => parent.postMessage(result.textContent, "*")).observe(result, { childList: true });</script>';
      writeFileSync(join(directory, 'content.html'), '<meta charset="utf-8"><style>' + stylesheet + '</style><div id="root"></div><pre id="result" hidden>PENDING</pre>'
        + errorCapture + '<script type="module">' + javascript.replace(/<\/script/gi, '<\\/script') + '</script>');
      writeFileSync(join(directory, 'test.html'), '<style>body{margin:0}</style><iframe src="content.html" style="display:block;border:0;width:' + scenario.width + 'px;height:' + scenario.height + 'px"></iframe><pre id="result" hidden>PENDING</pre>'
        + '<script>window.addEventListener("message", event => { if (event.source === document.querySelector("iframe").contentWindow) document.getElementById("result").textContent = event.data; });</script>');
      const args = ['--headless=new', '--dump-dom', '--virtual-time-budget=10000', '--disable-gpu', '--no-first-run',
        '--disable-background-networking', '--disable-extensions', '--force-device-scale-factor=1',
        '--window-size=' + scenario.width + ',' + (scenario.height + 200), '--user-data-dir=' + join(directory, 'profile')];
      if (process.env.VRCS_LEARNING_SCREENSHOTS) {
        mkdirSync(process.env.VRCS_LEARNING_SCREENSHOTS, { recursive: true });
        args.push('--screenshot=' + join(process.env.VRCS_LEARNING_SCREENSHOTS, name + '.png'));
      }
      const result = spawnSync(browser, [...args, pathToFileURL(join(directory, 'test.html')).href], {
        encoding: 'utf8', timeout: 30000, maxBuffer: 8 * 1024 * 1024,
      });
      assert.ifError(result.error);
      assert.equal(result.status, 0, result.stderr);
      const report = result.stdout.match(/<pre id="result" hidden="">([^<]*)<\/pre>/)?.[1];
      assert.equal(report, 'PASS', report || result.stderr);
    } finally {
      assert.ok(directory.startsWith(join(testDirectory, '.learning-workspace-browser-')));
      rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    }
  });
}

test("virtualized LearningInbox bounds mounted rows, preserves row memo stability during edits, handles keyboard/returnToList focus, and resets scroll on filters", {
  timeout: 45000,
  skip: !crossPlatformBrowser && "No installed Chrome or Edge executable was found.",
}, async () => {
  const bundle = await build({
    stdin: {
      resolveDir: join(testDirectory, ".."),
      loader: "tsx",
      contents: String.raw`
        import React, { StrictMode, useCallback, useMemo, useRef, useState } from 'react';
        import { createRoot } from 'react-dom/client';
        import { flushSync } from 'react-dom';
        import i18next from 'i18next';
        import { initReactI18next } from 'react-i18next';
        import en from './src/i18n/locales/en-US.json';
        import './src/styles.css';
        import './src/styles/app-shell.css';
        import './src/styles/layout/learning-workspace.css';
        import { LearningInbox } from './src/learning/components/LearningInbox';
        import { updateLearningItemEdits } from './src/learning/learning-edits';

        await i18next.use(initReactI18next).init({
          lng: 'en-US',
          resources: { 'en-US': { translation: en.translation } },
        });

        const initialItems = Array.from({ length: 120 }, (_, index) => {
          const id = index + 1;
          const kind = index % 3 === 0 ? 'word' : index % 3 === 1 ? 'sentence' : 'excerpt';
          const status = index < 20 ? 'analyzed' : 'collected';
          const withoutPreview = index % 4 === 0;
          return {
            id,
            kind,
            status,
            source_text: 'Item #' + id + ' text',
            working_text: 'Item #' + id + ' text',
            selected_text: null,
            source_translation: withoutPreview ? null : 'Preview translation for item #' + id,
            source_language: 'ja',
            source_subtitle_ids: [],
            dictionary_entries: [],
            analysis: null,
            analysis_summary: null,
            has_analysis: false,
            has_draft: false,
            draft: null,
            analysis_stale: false,
            draft_stale: false,
            anki_note_id: null,
            anki_sync_pending: false,
            created_at: '2026-10-18T08:00:00Z',
            updated_at: '2026-10-18T08:00:00Z',
          };
        });

        let setCompactViewport;

        function Harness() {
          const [compact, setCompact] = useState(false);
          const [items] = useState(initialItems);
          const [selectedId, setSelectedId] = useState(1);
          const [statusFilter, setStatusFilter] = useState('all');
          const [itemEdits, setItemEdits] = useState({});
          const [detailOpen, setDetailOpen] = useState(false);
          setCompactViewport = (next) => flushSync(() => setCompact(next));

          const visibleItems = useMemo(
            () => (statusFilter === 'all' ? items : items.filter((entry) => entry.status === statusFilter)),
            [items, statusFilter],
          );
          const selectedItem = useMemo(
            () => items.find((entry) => entry.id === selectedId) ?? null,
            [items, selectedId],
          );
          const editItem = useCallback((id, values) => {
            setItemEdits((current) => updateLearningItemEdits(current, id, values));
          }, []);
          const noop = useCallback(() => {}, []);
          const noopAsync = useCallback(async () => null, []);

          const workspace = useMemo(() => ({
            items: visibleItems,
            selectedId,
            selectedItem,
            setSelectedId,
            detailLoading: false,
            detailError: '',
            retrySelectedItem: noop,
            statusFilter,
            setStatusFilter,
            itemEdits,
            editItem,
            loading: false,
            loadingMore: false,
            hasMore: true,
            reload: noopAsync,
            loadMore: noopAsync,
            error: '',
            clearError: noop,
            itemErrors: {},
            getItemError: () => '',
            busyByItem: {},
            streamingAnalysisByItem: {},
            isItemBusy: () => false,
            isCollecting: () => false,
            isCaptured: () => false,
            captureBusyKeys: {},
            preferences: { profileId: '', model: '', defaultSpeakingLanguage: 'auto', explanationLanguage: 'en', explanationLevel: 'beginner', thinkingEnabled: false, reasoningControl: null },
            setExplanationLevel: noop,
            fillBlankPreferences: { choiceCount: 4, includeNativeOnFront: true },
            setFillBlankPreferences: noop,
            cardTemplates: {},
            customCardTemplates: [],
            customCardBlocks: [],
            collectSubtitle: noopAsync,
            collectSubtitles: noopAsync,
            collectLookup: noopAsync,
            patchItem: noopAsync,
            updateWorkingText: noopAsync,
            analyze: noopAsync,
            cancelAnalysis: noop,
            generateDraft: noopAsync,
            prepareFillBlank: noopAsync,
            generateFillBlank: noopAsync,
            fillBlankSectionLabels: () => ({}),
            saveDraft: noopAsync,
            exportItem: noopAsync,
            archiveItem: noopAsync,
            restoreItem: noopAsync,
            deleteItem: async () => false,
            applyItem: (item) => item,
            locale: 'en-US',
          }), [editItem, itemEdits, noop, noopAsync, selectedId, selectedItem, statusFilter, visibleItems]);

          return (
            <div className="workspace workspace-learning" style={{ width: compact ? 640 : 1120, height: 700, padding: 16 }}>
              <section className="learning-workspace" style={{ height: '100%' }}>
                <div className="learning-workspace-view">
                  <LearningInbox
                    workspace={workspace}
                    ankiEnabled={false}
                    ankiAvailable={false}
                    onOpenAiSettings={noop}
                    detailOpen={detailOpen}
                    onDetailOpen={setDetailOpen}
                    visible={true}
                    onOpenMaterials={noop}
                  />
                </div>
              </section>
            </div>
          );
        }

        const check = (cond, msg) => { if (!cond) throw new Error(msg); };
        const wait = async (pred, label) => {
          for (let i = 0; i < 120; i++) {
            if (pred()) return;
            await new Promise((r) => setTimeout(r, 20));
          }
          throw new Error('Timed out: ' + label);
        };
        const setInput = (el, value) => {
          Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value').set.call(el, value);
          el.dispatchEvent(new Event('input', { bubbles: true }));
        };

        try {
          flushSync(() => createRoot(document.getElementById('root')).render(<StrictMode><Harness /></StrictMode>));
          const list = document.querySelector('.learning-item-list');
          await wait(() => list.querySelectorAll('.learning-item-row').length > 0, 'initial inbox rows mounted');

          // 1. Virtual window bounds mounted rows for 120 items (> 40) and measures rows without preview text.
          const mountedAtTop = list.querySelectorAll('.learning-item-row').length;
          check(mountedAtTop > 0 && mountedAtTop <= 35, 'Expected bounded mounted rows at top, got ' + mountedAtTop);
          check(Boolean(list.querySelector('[data-virtual-spacer="true"]')), 'Expected bottom virtual spacer for 120 items');
          const rowWithoutPreview = list.querySelector('.learning-item-row[data-item-id="1"]');
          const rowWithPreview = list.querySelector('.learning-item-row[data-item-id="2"]');
          check(Boolean(rowWithoutPreview && rowWithPreview), 'Expected rows 1 and 2 mounted at top');
          await wait(
            () => rowWithoutPreview.getBoundingClientRect().height < rowWithPreview.getBoundingClientRect().height,
            'row without preview text rendered shorter than row with preview text',
          );

          // 2. Typing edits in detail view does not mutate/recreate row buttons (stable memoized rows).
          const editButton = [...document.querySelectorAll('.learning-copy-section button')]
            .find((btn) => btn.textContent.trim() === i18next.t('learning.detail.edit'));
          check(Boolean(editButton), 'Expected edit button in detail view');
          editButton.click();
          await wait(() => Boolean(document.querySelector('.learning-copy-section textarea')), 'detail textarea opened');
          const textarea = document.querySelector('.learning-copy-section textarea');
          const row2BeforeEdit = list.querySelector('.learning-item-row[data-item-id="2"]');
          let rowMutations = 0;
          const observer = new MutationObserver((records) => { rowMutations += records.length; });
          observer.observe(row2BeforeEdit, { attributes: true, childList: true, subtree: true, characterData: true });
          for (const text of ['Edit 1', 'Edit 12', 'Edit 123', 'Edit 1234']) {
            setInput(textarea, text);
            await new Promise((r) => requestAnimationFrame(r));
          }
          observer.disconnect();
          check(list.querySelector('.learning-item-row[data-item-id="2"]') === row2BeforeEdit && rowMutations === 0,
            'Non-active rows must not mutate or remount during detail keystrokes');

          // 3. ArrowDown / ArrowUp navigation scrolls off-screen items into view and focuses [data-item-id].
          list.scrollTop = 3200;
          await wait(() => !list.querySelector('.learning-item-row[data-item-id="1"]'), 'item 1 scrolled off-screen');
          const mountedAtMid = list.querySelectorAll('.learning-item-row').length;
          check(mountedAtMid > 0 && mountedAtMid <= 35, 'Expected bounded mounted rows at middle, got ' + mountedAtMid);
          check(list.querySelectorAll('[data-virtual-spacer="true"]').length === 2, 'Expected top and bottom spacers in middle');

          // Active item is still 1 (off-screen). Pressing ArrowDown moves to item 2, scrolls it into view, and focuses it.
          list.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }));
          await wait(() => document.activeElement?.dataset?.itemId === '2', 'ArrowDown scrolled and focused item 2');
          list.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp', bubbles: true }));
          await wait(() => document.activeElement?.dataset?.itemId === '1', 'ArrowUp scrolled and focused item 1');

          // 4. Filter changes (search, kind, status) reset scroll position to top and <=40 items skips virtualization.
          list.scrollTop = 2400;
          await wait(() => list.scrollTop > 2000, 'scrolled down before status filter');
          const analyzedPill = [...document.querySelectorAll('.learning-status-pills button')]
            .find((btn) => btn.textContent.trim() === i18next.t('learning.filters.analyzed'));
          check(Boolean(analyzedPill), 'Expected analyzed status filter pill');
          analyzedPill.click();
          await wait(() => list.scrollTop === 0 && list.querySelectorAll('.learning-item-row').length === 20,
            'status filter reset scrollTop to 0 and mounted all 20 items without virtualization');
          check(!list.querySelector('[data-virtual-spacer="true"]'), 'List with <= 40 items should skip virtualization spacers');

          const allPill = [...document.querySelectorAll('.learning-status-pills button')]
            .find((btn) => btn.textContent.trim() === i18next.t('learning.filters.all'));
          allPill.click();
          await wait(() => Boolean(list.querySelector('[data-virtual-spacer="true"]')), 'restored 120 items with virtualization');

          list.scrollTop = 2400;
          await wait(() => list.scrollTop > 2000, 'scrolled down before kind filter');
          const kindTrigger = document.querySelector('.learning-pane-search-row .dropdown-trigger');
          check(Boolean(kindTrigger), 'Expected kind filter dropdown trigger');
          kindTrigger.click();
          await wait(() => [...document.querySelectorAll('[role="option"]')].some((el) => el.textContent.trim() === i18next.t('learning.kinds.word')), 'kind filter options opened');
          [...document.querySelectorAll('[role="option"]')].find((el) => el.textContent.trim() === i18next.t('learning.kinds.word')).click();
          await wait(() => list.scrollTop === 0 && list.querySelectorAll('.learning-item-row').length === 40,
            'kind filter reset scrollTop to 0 and mounted all 40 word items without virtualization');
          check(!list.querySelector('[data-virtual-spacer="true"]'), 'List with exactly 40 items should skip virtualization spacers');
          kindTrigger.click();
          await wait(() => [...document.querySelectorAll('[role="option"]')].some((el) => el.textContent.trim() === i18next.t('learning.filters.all')), 'kind filter options reopened');
          [...document.querySelectorAll('[role="option"]')].find((el) => el.textContent.trim() === i18next.t('learning.filters.all')).click();
          await wait(() => Boolean(list.querySelector('[data-virtual-spacer="true"]')), 'restored all kinds with virtualization');

          list.scrollTop = 2400;
          await wait(() => list.scrollTop > 2000, 'scrolled down before search filter');
          const searchInput = document.querySelector('.learning-pane-filters input[type="search"]');
          setInput(searchInput, 'Item #50');
          await wait(() => list.scrollTop === 0 && list.querySelectorAll('.learning-item-row').length === 1,
            'search filter reset scrollTop to 0');
          setInput(searchInput, '');
          await wait(() => Boolean(list.querySelector('[data-virtual-spacer="true"]')), 'cleared search filter');

          // 5. Compact layout returnToList scrolls off-screen active item into view before focusing it.
          setCompactViewport(true);
          await wait(() => Boolean(list.querySelector('.learning-item-row[data-item-id="1"]')), 'compact view ready');
          list.scrollTop = 3600;
          await wait(() => !list.querySelector('.learning-item-row[data-item-id="1"]'), 'item 1 off-screen in compact mode');
          // Select item 1 programmatically via click on another row, then verify returnToList on an off-screen row:
          // Actually click item 1 after scrolling back to top, then scroll list off-screen while detail is open?
          // Better: open item 1, scroll list off-screen while detail is open, then click Back.
          list.scrollTop = 0;
          await wait(() => Boolean(list.querySelector('.learning-item-row[data-item-id="1"]')), 'item 1 mounted for click');
          list.querySelector('.learning-item-row[data-item-id="1"]').click();
          await wait(() => Boolean(document.querySelector('.learning-back-button')), 'compact detail opened');
          // Simulate list being scrolled far away before returning.
          list.scrollTop = 3600;
          list.dispatchEvent(new Event('scroll'));
          await new Promise((r) => setTimeout(r, 40));
          document.querySelector('.learning-back-button').click();
          await wait(() => document.activeElement?.dataset?.itemId === '1', 'returnToList scrolled off-screen item 1 into view and focused it');

          document.getElementById('result').textContent = JSON.stringify({
            status: 'PASS',
            mountedAtTop,
            mountedAtMid,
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
    outfile: "learning-inbox-virtual-test.js",
    format: "esm",
    platform: "browser",
    jsx: "automatic",
    loader: { ".md": "text" },
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });

  const directory = mkdtempSync(join(testDirectory, ".learning-inbox-virtual-browser-"));
  let browserProcess;
  let socket;
  try {
    const javascript = bundle.outputFiles.find((file) => file.path.endsWith(".js")).text;
    const stylesheet = bundle.outputFiles.find((file) => file.path.endsWith(".css")).text;
    const html = join(directory, "test.html");
    writeFileSync(
      html,
      '<!doctype html><style>' + stylesheet + '</style><div id="root"></div><pre id="result" hidden>PENDING</pre>'
      + '<script>window.addEventListener("error", e => document.getElementById("result").textContent = e.error?.stack ?? e.message)</script><script type="module">'
      + javascript.replace(/<\/script/gi, "<\\/script") + '</script>',
    );
    browserProcess = spawn(crossPlatformBrowser, [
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
    ], { timeout: 25000, windowsHide: true });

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
    const deadline = Date.now() + 20000;
    while (Date.now() < deadline) {
      const response = await send("Runtime.evaluate", {
        expression: "document.getElementById('result')?.textContent",
        returnByValue: true,
      }, sessionId);
      outcome = response.result?.value;
      if (outcome && outcome !== "PENDING") break;
      await new Promise((resolve) => setTimeout(resolve, 40));
    }

    if (process.env.VRCS_LEARNING_SCREENSHOTS) {
      mkdirSync(process.env.VRCS_LEARNING_SCREENSHOTS, { recursive: true });
      const shot = await send("Page.captureScreenshot", { format: "png" }, sessionId);
      writeFileSync(join(process.env.VRCS_LEARNING_SCREENSHOTS, "learning-inbox-virtualized.png"), Buffer.from(shot.data, "base64"));
    }

    let parsed;
    try {
      parsed = JSON.parse(outcome);
    } catch {
      assert.fail("Browser test failed:\n" + outcome);
    }
    assert.equal(parsed.status, "PASS");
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
