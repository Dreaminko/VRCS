import { useMemo } from "react";
import {
  createExternalStore,
  createKeyedListenerRegistry,
  useStoreValue,
  type SubscribableStore,
} from "../shared/external-store";
import type { SpeakerIdentity } from "./types";

// Late metadata updates both previews and saved rows without replaying text.
const speakers = new Map<string, SpeakerIdentity>();
const revisionStore = createExternalStore(0);
const speakerListeners = createKeyedListenerRegistry<string>();
const undefinedSnapshot = () => undefined;

export function useSpeakerIdentities(identities: readonly SpeakerIdentity[]): SpeakerIdentity[] {
  const currentRevision = useStoreValue(revisionStore);
  return useMemo(() => identities.map(identity => {
    const update = speakers.get(identity.id);
    return update ? { ...identity, display_name: update.display_name, user_id: update.user_id ?? identity.user_id } : identity;
  }), [identities, currentRevision]);
}

export function publishSpeakerIdentity(speaker: SpeakerIdentity) {
  const previous = speakers.get(speaker.id);
  if (
    previous
    && previous.display_name === speaker.display_name
    && previous.user_id === speaker.user_id
    && previous.index === speaker.index
  ) {
    return;
  }
  speakers.delete(speaker.id);
  speakers.set(speaker.id, speaker);
  if (speakers.size > 2_000) speakers.delete(speakers.keys().next().value!);
  revisionStore.update((value) => value + 1);
  speakerListeners.notify(speaker.id);
}

export function clearSpeakerIdentities() {
  if (!speakers.size) return;
  speakers.clear();
  revisionStore.update((value) => value + 1);
  speakerListeners.notifyAll();
}

export function useSpeakerIdentity(speaker: SpeakerIdentity | null | undefined) {
  const speakerId = speaker?.id;
  const store = useMemo<SubscribableStore<SpeakerIdentity | undefined>>(() => ({
    subscribe: (listener) => (speakerId ? speakerListeners.subscribe(speakerId, listener) : () => undefined),
    getSnapshot: () => (speakerId ? speakers.get(speakerId) : undefined),
    getServerSnapshot: undefinedSnapshot,
  }), [speakerId]);
  const update = useStoreValue(store, {
    enabled: Boolean(speakerId),
    disabledValue: undefinedSnapshot,
  });
  return useMemo(
    () => (update && speaker
      ? { ...speaker, display_name: update.display_name, user_id: update.user_id ?? speaker.user_id }
      : speaker),
    [speaker, update],
  );
}
