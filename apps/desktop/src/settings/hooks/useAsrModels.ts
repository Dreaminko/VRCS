import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { open } from "@tauri-apps/plugin-dialog";

import { providersApi } from "../../providers/api";
import { localizedError } from "../../shared/app-utils";
import type {
  ApiProfileView,
  QwenModelRecord,
  QwenRuntimeStatus,
  ProviderDefinition,
} from "../../providers/types";
import type { Settings } from "../types";
import {
  recognitionServicesForProfile,
  recognitionSilenceMinimum,
  selectRecognitionService,
} from "../../providers/recognition-services";
import { selectRecognitionSource } from "../settings-derived";
import { notifyLocalRuntimeAvailable } from "../local-gpu";
import type { SettingsDraftController } from "./useSettingsDraft";

function isQwenTransferBusy(models: QwenModelRecord[], runtime: QwenRuntimeStatus | null): boolean {
  return models.some((model) => ["downloading", "verifying"].includes(model.status))
    || runtime?.status === "loading"
    || ["downloading", "verifying"].includes(runtime?.installation.status ?? "");
}

export function useAsrModels({
  active,
  settings,
  onModelsChanged,
  draftController,
  apiProfiles,
  providerDefinitions,
}: {
  active: boolean;
  settings: Settings;
  onModelsChanged: () => Promise<void>;
  draftController: SettingsDraftController;
  apiProfiles: ApiProfileView[];
  providerDefinitions: ProviderDefinition[];
}) {
  const { t } = useTranslation();
  const [qwenModels, setQwenModels] = useState<QwenModelRecord[]>([]);
  const qwenModelsRef = useRef(qwenModels);
  qwenModelsRef.current = qwenModels;
  const [qwenModelsReady, setQwenModelsReady] = useState(false);
  const [qwenModelsLoading, setQwenModelsLoading] = useState(active);
  const [qwenRuntime, setQwenRuntime] = useState<QwenRuntimeStatus | null>(null);
  const [qwenMessage, setQwenMessage] = useState("");
  const [modelDirectoryText, setModelDirectoryText] = useState(settings.storage.model_directory);
  const qwenRequestIdRef = useRef(0);
  const qwenInFlightRef = useRef<Promise<boolean | null> | null>(null);

  useEffect(() => {
    setModelDirectoryText(settings.storage.model_directory);
  }, [settings.storage.model_directory]);

  const fetchQwenModels = useCallback(async (isCancelled: () => boolean): Promise<boolean | null> => {
    const requestId = ++qwenRequestIdRef.current;
    if (!isCancelled()) {
      setQwenModelsLoading(true);
    }
    const task = (async (): Promise<boolean | null> => {
      try {
        const [next, runtime] = await Promise.all([providersApi.qwenModels(), providersApi.qwenRuntime()]);
        if (isCancelled() || requestId !== qwenRequestIdRef.current) return false;
        const wasBusy = qwenModelsRef.current.some((model) => ["downloading", "verifying"].includes(model.status));
        qwenModelsRef.current = next;
        setQwenModels((current) => JSON.stringify(current) === JSON.stringify(next) ? current : next);
        if (wasBusy && !next.some((model) => ["downloading", "verifying"].includes(model.status))) {
          void onModelsChanged().catch(() => undefined);
        }
        notifyLocalRuntimeAvailable(runtime.available);
        setQwenRuntime((current) => JSON.stringify(current) === JSON.stringify(runtime) ? current : runtime);
        setQwenModelsReady(true);
        setQwenMessage("");
        setQwenModelsLoading(false);
        return isQwenTransferBusy(next, runtime);
      } catch (reason) {
        if (isCancelled() || requestId !== qwenRequestIdRef.current) return false;
        setQwenMessage(localizedError(reason, t, "errors.asr.models"));
        setQwenModelsLoading(false);
        return null;
      } finally {
        if (requestId === qwenRequestIdRef.current) {
          qwenInFlightRef.current = null;
        }
      }
    })();
    qwenInFlightRef.current = task;
    return task;
  }, [onModelsChanged, t]);
  const loadQwenModels = useCallback(
    () => fetchQwenModels(() => false),
    [fetchQwenModels],
  );
  const retryQwenModels = useCallback(async () => {
    if (qwenInFlightRef.current) {
      await qwenInFlightRef.current;
      return;
    }
    await loadQwenModels();
  }, [loadQwenModels]);

  const transferBusy = isQwenTransferBusy(qwenModels, qwenRuntime);

  useEffect(() => {
    if (!active) {
      setQwenModelsLoading(false);
      return;
    }
    let cancelled = false;
    void fetchQwenModels(() => cancelled);
    return () => {
      cancelled = true;
    };
  }, [active, fetchQwenModels]);

  useEffect(() => {
    if (!active || !transferBusy) return;
    let cancelled = false;
    let timer: number | null = null;
    const schedule = (delay = 750) => {
      if (cancelled || document.hidden || timer !== null) return;
      timer = window.setTimeout(() => {
        timer = null;
        void poll();
      }, delay);
    };
    const poll = async () => {
      if (cancelled || document.hidden) return;
      if (timer !== null) {
        window.clearTimeout(timer);
        timer = null;
      }
      const status = await fetchQwenModels(() => cancelled);
      if (cancelled) return;
      if (status === true) schedule(750);
      else if (status === null) schedule(3_000);
    };
    const onVisibility = () => {
      if (!document.hidden) void poll();
    };
    document.addEventListener("visibilitychange", onVisibility);
    schedule();
    return () => {
      cancelled = true;
      if (timer !== null) window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [active, transferBusy, fetchQwenModels]);

  const updateAsr = <K extends keyof Settings["asr"]>(
    key: K,
    value: Settings["asr"][K],
  ) => {
    draftController.applySettings((current) => {
      const nextAsr = { ...current.asr, [key]: value };
      return { ...current, asr: nextAsr };
    });
  };

  const applyAsrSelection = (select: (asr: Settings["asr"]) => Settings["asr"]) => {
    draftController.applySettings((current) => {
      const asr = select(current.asr);
      const profile = apiProfiles.find((item) => item.id === asr.active_profile_id);
      const service = recognitionServicesForProfile(profile, providerDefinitions)
        .find((item) => item.id === asr.backend);
      return {
        ...current,
        asr,
        vad: {
          ...current.vad,
          silence_seconds: Math.max(current.vad.silence_seconds, recognitionSilenceMinimum(asr.backend, service)),
        },
      };
    });
  };

  const updateRecognitionSource = (source: string) => {
    applyAsrSelection((asr) => selectRecognitionSource(asr, source, apiProfiles, providerDefinitions));
  };

  const updateRecognitionService = (serviceId: string) => {
    applyAsrSelection((asr) => {
      const profile = apiProfiles.find((item) => item.id === asr.active_profile_id);
      const service = recognitionServicesForProfile(profile, providerDefinitions)
        .find((item) => item.id === serviceId);
      return service ? selectRecognitionService(asr, service) : asr;
    });
  };

  const updateManagedQwen = <K extends keyof Settings["asr"]["managed_qwen"]>(
    key: K,
    value: Settings["asr"]["managed_qwen"][K],
  ) => {
    draftController.applySettings((current) => ({
      ...current,
      asr: { ...current.asr, managed_qwen: { ...current.asr.managed_qwen, [key]: value } },
    }));
  };

  const updateVad = <K extends keyof Settings["vad"]>(
    key: K,
    value: Settings["vad"][K],
  ) => {
    draftController.applySettings((current) => ({
      ...current,
      vad: { ...current.vad, [key]: value },
    }));
  };

  const updateModelDirectory = (value: string) => {
    const directory = value.trim();
    if (!directory) {
      setQwenMessage(t("settings.recognition.modelDirectoryRequired"));
      return;
    }
    setModelDirectoryText(directory);
    if (directory === draftController.getCurrent().storage.model_directory) return;
    draftController.applySettings(
      (current) => ({
        ...current,
        storage: { ...current.storage, model_directory: directory },
      }),
      () => {
        void loadQwenModels();
        void onModelsChanged().catch(() => undefined);
      },
    );
  };

  const chooseModelDirectory = async () => {
    try {
      const directory = await open({
        directory: true,
        multiple: false,
        title: t("settings.recognition.chooseModelDirectory"),
      });
      if (typeof directory === "string") updateModelDirectory(directory);
    } catch (reason) {
      setQwenMessage(localizedError(reason, t, "errors.dialog.folder"));
    }
  };

  const runQwenAction = async (
    model: QwenModelRecord,
    action: (id: string) => Promise<unknown>,
  ) => {
    try {
      await action(model.id);
      setQwenMessage("");
      await loadQwenModels();
      await onModelsChanged();
    } catch (reason) {
      setQwenMessage(localizedError(reason, t, "errors.asr.models"));
    }
  };
  const removeQwenModel = async (model: QwenModelRecord) => {
    await runQwenAction(model, providersApi.deleteQwenModel);
  };

  const runQwenRuntimeAction = async (action: () => Promise<unknown>) => {
    try {
      await action();
      setQwenMessage("");
      await loadQwenModels();
    } catch (reason) {
      setQwenMessage(localizedError(reason, t, "errors.asr.download"));
    }
  };

  return {
    qwenModels,
    qwenModelsReady,
    qwenModelsLoading,
    qwenRuntime,
    qwenMessage,
    modelDirectoryText,
    setModelDirectoryText,
    updateAsr,
    updateRecognitionSource,
    updateRecognitionService,
    updateManagedQwen,
    updateVad,
    updateModelDirectory,
    chooseModelDirectory,
    retryQwenModels,
    downloadQwenModel: (model: QwenModelRecord) => runQwenAction(model, providersApi.downloadQwenModel),
    downloadQwenRuntime: () => runQwenRuntimeAction(providersApi.downloadQwenRuntime),
    cancelQwenRuntimeDownload: () => runQwenRuntimeAction(providersApi.cancelQwenRuntimeDownload),
    cancelQwenDownload: (model: QwenModelRecord) => runQwenAction(model, providersApi.cancelQwenDownload),
    verifyQwenModel: (model: QwenModelRecord) => runQwenAction(model, providersApi.verifyQwenModel),
    removeQwenModel,
  };
}
