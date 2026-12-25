import assert from "node:assert/strict";
import test from "node:test";

import type { AutomationExecutedEvent } from "../src/shared/protocol/runtime.ts";
import {
  DEFAULT_SYSTEM_NOTIFICATION_PREFERENCES,
  planAutomationNotifications,
  sendSystemNotification,
  type SystemNotificationPayload,
  type SystemNotificationRuntime,
} from "../src/shared/system-notifications.ts";

const LABELS = {
  succeededTitle: "Automation succeeded",
  executedMessage: "Automation ran: JP Switch",
  failedMessage: "Automation failed: JP Switch",
};

function makeEvent(overrides: Partial<AutomationExecutedEvent> = {}): AutomationExecutedEvent {
  return {
    automation_id: "rule-1",
    automation_name: "JP Switch",
    status: "succeeded",
    trigger_type: "vrchat.world_entered",
    undo_available: true,
    mutated_runtime: true,
    executed_any: true,
    notify_on_success: false,
    notifications: [],
    error: null,
    finished_at: "2026-12-25T08:00:00Z",
    ...overrides,
  };
}

test("plans automatic system notification when global or per-rule notify-on-success is enabled", () => {
  const event = makeEvent();

  const offPlan = planAutomationNotifications(
    event,
    { enabled: true, notifyOnAutomationSuccess: false, silent: false },
    LABELS,
  );
  assert.deepEqual(offPlan.inAppToast, { message: LABELS.executedMessage, undoAvailable: true });
  assert.deepEqual(offPlan.systemNotifications, []);

  const globalOnPlan = planAutomationNotifications(
    event,
    { enabled: true, notifyOnAutomationSuccess: true, silent: true },
    LABELS,
  );
  assert.deepEqual(globalOnPlan.systemNotifications, [
    {
      title: LABELS.succeededTitle,
      body: LABELS.executedMessage,
      tone: "success",
      silent: true,
    },
  ]);

  const ruleOnPlan = planAutomationNotifications(
    makeEvent({ notify_on_success: true, mutated_runtime: false, undo_available: false }),
    { enabled: true, notifyOnAutomationSuccess: false, silent: false },
    LABELS,
  );
  assert.equal(ruleOnPlan.inAppToast, null);
  assert.deepEqual(ruleOnPlan.systemNotifications, [
    {
      title: LABELS.succeededTitle,
      body: LABELS.executedMessage,
      tone: "success",
      silent: false,
    },
  ]);
});

test("plans custom system-only and dual-channel notify blocks without duplicate success spam", () => {
  const systemOnly = planAutomationNotifications(
    makeEvent({
      mutated_runtime: false,
      undo_available: false,
      notify_on_success: true,
      notifications: [
        {
          title: "JP World",
          message: "Switched to Japanese",
          tone: "info",
          channel: "system",
        },
      ],
    }),
    { enabled: true, notifyOnAutomationSuccess: true, silent: false },
    LABELS,
  );
  assert.equal(systemOnly.inAppToast, null);
  assert.deepEqual(systemOnly.systemNotifications, [
    {
      title: "JP World",
      body: "Switched to Japanese",
      tone: "info",
      silent: false,
    },
  ]);

  const bothChannels = planAutomationNotifications(
    makeEvent({
      notifications: [
        {
          title: "",
          message: "Entered Tokyo",
          tone: "warning",
          channel: "both",
        },
      ],
    }),
    { enabled: true, notifyOnAutomationSuccess: true, silent: false },
    LABELS,
  );
  assert.deepEqual(bothChannels.inAppToast, {
    message: "Entered Tokyo",
    undoAvailable: true,
  });
  assert.deepEqual(bothChannels.systemNotifications, [
    {
      title: "JP Switch",
      body: "Entered Tokyo",
      tone: "warning",
      silent: false,
    },
  ]);
});

test("suppresses OS notifications when master switch is disabled while preserving in-app toast", () => {
  const plan = planAutomationNotifications(
    makeEvent({
      notify_on_success: true,
      notifications: [
        {
          title: "Hello",
          message: "World",
          tone: "success",
          channel: "both",
        },
      ],
    }),
    { enabled: false, notifyOnAutomationSuccess: true, silent: false },
    LABELS,
  );
  assert.deepEqual(plan.inAppToast, { message: "World", undoAvailable: true });
  assert.deepEqual(plan.systemNotifications, []);
});

test("sendSystemNotification respects global toggle and dispatches via native runtime", async () => {
  const sent: Array<Required<SystemNotificationPayload>> = [];
  const runtime: SystemNotificationRuntime = {
    isNative: () => true,
    sendNative: async (payload) => {
      sent.push(payload);
    },
  };

  const skipped = await sendSystemNotification(
    { title: "Test", body: "Body" },
    {
      preferences: { ...DEFAULT_SYSTEM_NOTIFICATION_PREFERENCES, enabled: false },
      runtime,
    },
  );
  assert.equal(skipped, false);
  assert.equal(sent.length, 0);

  const delivered = await sendSystemNotification(
    { title: "  ", body: "Hello VRCS", tone: "success" },
    {
      preferences: { enabled: true, notifyOnAutomationSuccess: false, silent: true },
      runtime,
    },
  );
  assert.equal(delivered, true);
  assert.deepEqual(sent, [
    {
      title: "VRCS",
      body: "Hello VRCS",
      tone: "success",
      silent: true,
    },
  ]);
});
