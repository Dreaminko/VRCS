import { Clock3 } from "lucide-react";
import { useTranslation } from "react-i18next";

import { useConversationSummary } from "../../conversations/conversation-store";
import { conversationTime } from "../../shared/app-utils";
import { useTimeFormat } from "../../shared/useTimeFormat";

export function PastConversationNotice({
  conversationId = null,
  locale,
  onReturnCurrent,
}: {
  conversationId?: string | null;
  locale: string;
  onReturnCurrent: () => void;
}) {
  const { t } = useTranslation();
  const { timeFormatPreference } = useTimeFormat();
  const conversation = useConversationSummary(conversationId);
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
