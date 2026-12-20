import { lazy } from "react";

import { createLazyModuleLoader } from "../shared/lazy-module";
import type { SettingsCategory } from "./settings-types";

const loadSystemSettingsSection = createLazyModuleLoader(() => import("./sections/SystemSettingsSection"));
const loadRecognitionSettingsSection = createLazyModuleLoader(() => import("./sections/RecognitionSettingsSection"));
const loadCaptureSettingsSection = createLazyModuleLoader(() => import("./sections/CaptureSettingsSection"));
const loadTranslationSettingsSection = createLazyModuleLoader(() => import("./sections/TranslationSettingsSection"));
const loadGlossarySettingsSection = createLazyModuleLoader(() => import("./sections/GlossarySettingsSection"));
const loadApiSettingsSection = createLazyModuleLoader(() => import("./sections/ApiSettingsSection"));
const loadLearningSettingsSection = createLazyModuleLoader(() => import("./sections/LearningSettingsSection"));
const loadConnectionSettingsSection = createLazyModuleLoader(() => import("./sections/ConnectionSettingsSection"));
const loadOcrSettingsSection = createLazyModuleLoader(() => import("./sections/OcrSettingsSection"));
const loadAboutSettingsSection = createLazyModuleLoader(() => import("./sections/AboutSettingsSection"));
const loadVrOverlaySettingsSection = createLazyModuleLoader(() => import("./sections/VrOverlaySettingsSection"));

const SECTION_LOADERS: Partial<Record<SettingsCategory, () => Promise<unknown>>> = {
  system: loadSystemSettingsSection,
  recognition: loadRecognitionSettingsSection,
  audio: loadCaptureSettingsSection,
  translation: loadTranslationSettingsSection,
  glossary: loadGlossarySettingsSection,
  api: loadApiSettingsSection,
  learning: loadLearningSettingsSection,
  connections: loadConnectionSettingsSection,
  vision: loadOcrSettingsSection,
  ocr: loadOcrSettingsSection,
  about: loadAboutSettingsSection,
  vr_overlay: loadVrOverlaySettingsSection,
};

export function preloadSettingsSection(category: SettingsCategory): void {
  const loader = SECTION_LOADERS[category];
  if (loader) void loader().catch(() => undefined);
}

export const LazySystemSettingsSection = lazy(() => loadSystemSettingsSection().then(
  ({ SystemSettingsSection }) => ({ default: SystemSettingsSection }),
));

export const LazyRecognitionSettingsSection = lazy(() => loadRecognitionSettingsSection().then(
  ({ RecognitionSettingsSection }) => ({ default: RecognitionSettingsSection }),
));

export const LazyCaptureSettingsSection = lazy(() => loadCaptureSettingsSection().then(
  ({ CaptureSettingsSection }) => ({ default: CaptureSettingsSection }),
));

export const LazyTranslationSettingsSection = lazy(() => loadTranslationSettingsSection().then(
  ({ TranslationSettingsSection }) => ({ default: TranslationSettingsSection }),
));

export const LazyGlossarySettingsSection = lazy(() => loadGlossarySettingsSection().then(
  ({ GlossarySettingsSection }) => ({ default: GlossarySettingsSection }),
));

export const LazyApiSettingsSection = lazy(() => loadApiSettingsSection().then(
  ({ ApiSettingsSection }) => ({ default: ApiSettingsSection }),
));

export const LazyLearningSettingsSection = lazy(() => loadLearningSettingsSection().then(
  ({ LearningSettingsSection }) => ({ default: LearningSettingsSection }),
));

export const LazyConnectionSettingsSection = lazy(() => loadConnectionSettingsSection().then(
  ({ ConnectionSettingsSection }) => ({ default: ConnectionSettingsSection }),
));

export const LazyOcrSettingsSection = lazy(() => loadOcrSettingsSection().then(
  ({ OcrSettingsSection }) => ({ default: OcrSettingsSection }),
));

export const LazyAboutSettingsSection = lazy(() => loadAboutSettingsSection().then(
  ({ AboutSettingsSection }) => ({ default: AboutSettingsSection }),
));

export const LazyVrOverlaySettingsSection = lazy(() => loadVrOverlaySettingsSection().then(
  ({ VrOverlaySettingsSection }) => ({ default: VrOverlaySettingsSection }),
));
