import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { useI18n } from "../lib/i18n";
import { errorMessage } from "./shared";

export function VaultProtection({ localLock, signedIn }: { localLock: boolean; signedIn: boolean }) {
  const { tr } = useI18n();
  const [enabled, setEnabled] = useState<boolean>();
  const [pin, setPin] = useState("");
  const [next, setNext] = useState("");
  const [code, setCode] = useState("");
  const [shown, setShown] = useState("");
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (localLock) void invoke<boolean>("password_lock_enabled").then(setEnabled, e => setMessage(errorMessage(e)));
  }, [localLock]);
  useEffect(() => {
    if (!shown) return;
    const timer = window.setTimeout(() => setShown(""), 30000);
    return () => window.clearTimeout(timer);
  }, [shown]);
  async function run(action: () => Promise<void>) {
    setBusy(true);
    setMessage("");
    try { await action(); }
    catch (e) {
      setMessage(e === "PASSWORD_LOCKED"
        ? tr("Сначала разблокируйте раздел «Пароли».", "Unlock Passwords first.")
        : errorMessage(e));
    } finally { setBusy(false); }
  }
  function changeLock(replacement: string) {
    void run(async () => {
      await invoke("password_lock", { pin, replacement });
      setNext("");
      setPin("");
      setEnabled(Boolean(replacement));
      setMessage(replacement ? tr("Пароли заблокированы.", "Passwords locked.") : tr("Блокировка отключена.", "Lock disabled."));
    });
  }
  return <div className="vault-protection">
    {enabled !== undefined && <fieldset disabled={busy}>
      <legend>{tr("PIN или пароль на этом устройстве", "Local PIN or password")}</legend>
      <small>{tr("Разблокировка действует до выхода из приложения или смены аккаунта. При включённой блокировке агенты не получают пароли.", "Unlock lasts until you quit or switch accounts. The lock also blocks agent access to passwords.")}</small>
      {enabled && <input type="password" autoComplete="off" placeholder={tr("Текущий PIN или пароль", "Current PIN or password")} value={pin} onChange={e => setPin(e.target.value)} />}
      <input type="password" autoComplete="new-password" placeholder={tr("Новый PIN или пароль, от 6 символов", "New PIN or password, 6+ characters")} value={next} onChange={e => setNext(e.target.value)} />
      <div>
        <button className="pill" disabled={next.length < 6 || (enabled && !pin)} onClick={() => changeLock(next)}>{tr("Сохранить", "Save")}</button>
        {enabled && <button className="pill" disabled={!pin} onClick={() => changeLock("")}>{tr("Отключить блокировку", "Disable lock")}</button>}
      </div>
    </fieldset>}
    {signedIn && <fieldset disabled={busy}>
      <legend>{tr("Ключ восстановления облака", "Cloud recovery key")}</legend>
      <small>{tr("Храните ключ отдельно. С ним можно открыть облачную копию на другом устройстве.", "Keep this key safe. It unlocks your cloud copy on another device.")}</small>
      {shown ? <>
        <code>{shown}</code>
        <div>
          <button className="pill" onClick={() => void run(async () => {
            await navigator.clipboard.writeText(shown);
            setMessage(tr("Ключ скопирован.", "Key copied."));
          })}>{tr("Скопировать", "Copy")}</button>
          <button className="pill" onClick={() => setShown("")}>{tr("Скрыть", "Hide")}</button>
        </div>
      </> : <button className="pill" onClick={() => void run(async () => setShown(await invoke<string>("cloud_recovery")))}>{tr("Показать ключ", "Show key")}</button>}
      <input type="password" autoComplete="off" placeholder={tr("Ключ с другого устройства", "Key from another device")} value={code} onChange={e => setCode(e.target.value)} />
      <button className="pill" disabled={!code.trim()} onClick={() => void run(async () => {
        await invoke("cloud_recovery", { code });
        setCode("");
        setShown("");
        setMessage(tr("Копия разблокирована. Запустите синхронизацию.", "Copy unlocked. Start syncing."));
      })}>{tr("Разблокировать копию", "Unlock copy")}</button>
    </fieldset>}
    {message && <p role="status">{message}</p>}
  </div>;
}
