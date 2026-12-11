import { invoke } from "@tauri-apps/api/core";
import type { Topic } from "./model";

export function setTopicPrivacy(topicId: string, privateByDefault: boolean) {
  return invoke<Topic>("set_topic_privacy", { topicId, privateByDefault });
}
