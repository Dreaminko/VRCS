import { MessageSquare, Mic, Volume2 } from "lucide-react";

export function SourceIcon({ source }: { source?: string | null }) {
  if (source === "microphone") {
    return <Mic aria-hidden="true" />;
  }
  if (source === "chatbox" || source === "vrchat_chatbox") {
    return <MessageSquare aria-hidden="true" />;
  }
  return <Volume2 aria-hidden="true" />;
}
