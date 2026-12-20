import { Clock3 } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { ConversationSummary } from "../../conversations/conversations";
import { useConversationSummary } from "../../conversations/conversation-store";
import { conversationTime } from "../../shared/app-utils";
import { useTimeFormat } from "../../shared/useTimeFormat";

export function PastConversationNotice({
  conversation: conversationProp,
  conversationId = null,
  locale,
  onReturnCurrent,
}: {
  conversation?: ConversationSummary;
  conversationId?: string | null;
  locale: string;
  onReturnCurrent: () => void;
}) {
  const { t } = useTranslation();
  const { timeFormatPreference } = useTimeFormat();
  const storeConversation = useConversationSummary(
    conversationId,
    conversationProp === undefined,
  );
  const conversation = conversationProp ?? storeConversation;
  if (!conversation) return null;

  return (
    <div className="conversation-history-notice">
      <Clock3 size={15} />
      <span>
        {t("conversations.viewingPast", {
          time: conversationTime(
            conversation.startedAt,
            locale,
            t("date.today"),
            t("date.yesterday"),
            timeFormatPreference,
          ),
        })}
      </span>
      <button type="button" onClick={onReturnCurrent}>
        {t("conversations.returnCurrent")}
      </button>
    </div>
  );
}
