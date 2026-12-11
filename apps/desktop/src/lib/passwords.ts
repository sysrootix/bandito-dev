import { invoke } from "@tauri-apps/api/core";

export type PasswordBulkAction = "allow_agents" | "deny_agents" | "delete";

export function bulkUpdatePasswords(ids: string[], action: PasswordBulkAction) {
  return invoke<void>("bulk_update_passwords", { ids, action });
}

export function getPasswordTotp(id: string) {
  return invoke<{
    code: string;
    validUntil: number;
    nextCode: string;
    nextValidUntil: number;
    hideAt: number;
  } | null>("get_password_totp", { id });
}
