import { Fragment, useRef, useState } from "react";
import {
  ArrowRight,
  Check,
  Cloud,
  Folder,
  Keyboard,
  UserRound,
} from "lucide-react";
import { sections } from "../lib/navigation";
import { APP_NAME } from "../config/brand";
import { avatarAccept, avatarSource, readAvatarFile } from "../lib/avatar";
import {
  brainFolders,
  type CloudSessionStatus,
  type VaultSnapshot,
} from "../lib/model";
import { accountSyncLabel, SoundPackSelector } from "./AuthScreen";
import { errorMessage, Modal } from "./shared";
import "./settings-modal.css";

export function SettingsModal({
  session,
  snapshot,
  busy,
  close,
  saveAvatar,
  syncAvatar,
  applyBrain,
  openProtection,
}: {
  session: CloudSessionStatus;
  snapshot: VaultSnapshot | null;
  busy: boolean;
  close: () => void;
  saveAvatar: (value: string) => Promise<boolean>;
  syncAvatar: () => Promise<void>;
  applyBrain: () => Promise<boolean>;
  openProtection: () => void;
}) {
  const picker = useRef<HTMLInputElement>(null);
  const [savingPhoto, setSavingPhoto] = useState(false);
  const [photoStatus, setPhotoStatus] = useState("");
  const [structureError, setStructureError] = useState("");
  const name = session.display_name || session.email || APP_NAME;
  const photo = avatarSource(snapshot?.settings.avatar_data_url);
  const complete =
    snapshot &&
    brainFolders.every(([id]) => snapshot.topics.some((t) => t.id === id));

  async function changePhoto(file: File) {
    setSavingPhoto(true);
    setPhotoStatus("");
    try {
      if (!(await saveAvatar(await readAvatarFile(file))))
        throw new Error("Не удалось сохранить фото. Попробуйте ещё раз.");
      setPhotoStatus("Фото сохранено");
      void syncAvatar().catch(() =>
        setPhotoStatus(
          "Фото сохранено на этом устройстве. Синхронизация пока недоступна.",
        ),
      );
    } catch (cause) {
      setPhotoStatus(errorMessage(cause));
    } finally {
      setSavingPhoto(false);
    }
  }

  return (
    <Modal title="Настройки" close={close}>
      <div className="settings-content">
        <section className="settings-card">
          <SoundPackSelector label="Звук и отклик" />
        </section>
        <section className="settings-card">
          <h3>
            <UserRound size={16} />
            Профиль и аккаунт
          </h3>
          <div className="settings-identity">
            <span className="settings-avatar" aria-hidden="true">
              {photo ? (
                <img src={photo} alt="" />
              ) : (
                Array.from(name)[0]?.toLocaleUpperCase()
              )}
            </span>
            <div>
              <strong>{name}</strong>
              {session.email && <small>{session.email}</small>}
              <button
                className="profile-upload"
                disabled={!snapshot || busy || savingPhoto}
                onClick={() => picker.current?.click()}
              >
                Изменить фото профиля
              </button>
            </div>
          </div>
          <input
            type="file"
            hidden
            accept={avatarAccept}
            ref={picker}
            onChange={(event) => {
              const file = event.target.files?.[0];
              event.target.value = "";
              if (file) void changePhoto(file);
            }}
          />
          {photoStatus && <p role="status">{photoStatus}</p>}
          <small className="settings-sync">
            <Cloud size={14} />
            {accountSyncLabel(session)}
          </small>
        </section>
        <section className="settings-card">
          <h3>
            <Folder size={16} />
            Хранилище и структура
          </h3>
          <code>{snapshot?.vault_path ?? "Путь пока недоступен"}</code>
          <div className="settings-actions">
            {complete ? (
              <span className="settings-complete" role="status">
                Структура Brain активна <Check size={15} />
              </span>
            ) : (
              <button
                className="settings-apply"
                disabled={!snapshot || busy}
                onClick={async () => {
                  setStructureError("");
                  if (!(await applyBrain()))
                    setStructureError(
                      "Не удалось применить структуру. Попробуйте ещё раз.",
                    );
                }}
              >
                Применить структуру Brain
              </button>
            )}
            <button className="settings-jump" onClick={openProtection}>
              Защита и копии <ArrowRight size={14} />
            </button>
          </div>
          {structureError && <p role="alert">{structureError}</p>}
        </section>
        <section className="settings-card">
          <h3>
            <Keyboard size={16} />
            Горячие клавиши
          </h3>
          <dl className="settings-shortcuts">
            {[
              ["⌘ [", "Назад"],
              ["⌘ ]", "Вперёд"],
              ["⌘ \\", "Показать или скрыть темы"],
              ...sections.map((section, index) => [
                "⌘ " + (index + 1),
                section.title,
              ]),
              ["⌘ N", "Новая заметка в теме или новый разговор"],
              ["⌘ K", "Быстрый поиск"],
              ["⌘ ,", "Настройки"],
              ["Esc", "Закрыть окно"],
            ].map(([keys, action]) => (
              <Fragment key={keys}>
                <dt>
                  <kbd>{keys}</kbd>
                </dt>
                <dd>{action}</dd>
              </Fragment>
            ))}
          </dl>
        </section>
      </div>
    </Modal>
  );
}
