import { useRef, useState } from "react";
import { Camera } from "lucide-react";
import mascot from "../assets/bandito-avatar.png";
import silverMascot from "../assets/bandito-avatar-silver.jpg";
import {
  avatarAccept,
  avatarSource,
  cropAvatar,
  readAvatarFile,
} from "../lib/avatar";
import { APP_NAME } from "../config/brand";
import type { CloudSessionStatus } from "../lib/model";
import { AccountDevices } from "./AuthScreen";
import { errorMessage } from "./shared";

const presets = [
  { name: "Янтарный енот", src: mascot },
  { name: "Серебряный енот", src: silverMascot },
  { name: "Инициалы", src: null },
] as const;

export function ProfileSettings({
  session,
  avatarUrl,
  onAvatarChange,
  cloudSync,
  logout,
  busy,
  changeAccount,
}: {
  session: CloudSessionStatus;
  avatarUrl?: string | null;
  onAvatarChange: (value: string | null) => Promise<boolean>;
  cloudSync: () => Promise<void>;
  logout: () => Promise<void>;
  busy: boolean;
  changeAccount: (work: () => Promise<void>) => Promise<void>;
}) {
  const [message, setMessage] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const title = session.display_name || session.email || APP_NAME;
  const initial = Array.from(title)[0]?.toLocaleUpperCase();
  const image = avatarSource(avatarUrl);
  const portrait = image ? (
    <img src={image} alt="" className="account-avatar-img" />
  ) : (
    initial
  );

  async function run(work: () => Promise<void>) {
    setMessage("");
    try {
      await changeAccount(work);
    } catch (cause) {
      setMessage(errorMessage(cause));
    }
  }
  function change(load: () => Promise<string | null>) {
    void run(async () => {
      const value = await load();
      if (!(await onAvatarChange(value)))
        throw new Error("Фото не сохранено. Попробуйте ещё раз.");
      setMessage(value ? "Фото сохранено" : "Установлены инициалы");
      try {
        if (navigator.onLine) await cloudSync();
      } catch {
        setMessage(
          "Фото сохранено на этом устройстве. Синхронизация пока недоступна.",
        );
      }
    });
  }

  return (
    <div className="settings-card profile-content" aria-busy={busy}>
      <div className="profile-person">
        <button
          className="profile-portrait"
          aria-label="Изменить фото профиля"
          disabled={busy}
          onClick={() => input.current?.click()}
        >
          {portrait}
          <span className="profile-camera">
            <Camera size={20} />
          </span>
        </button>
        <div className="profile-identity">
          <strong>{title}</strong>
          {session.email && <small>{session.email}</small>}
          <button
            className="profile-upload"
            disabled={busy}
            onClick={() => input.current?.click()}
          >
            Загрузить фото
          </button>
        </div>
      </div>
      <input
        hidden
        type="file"
        ref={input}
        accept={avatarAccept}
        onChange={(event) => {
          const file = event.target.files?.[0];
          event.target.value = "";
          if (file) change(() => readAvatarFile(file));
        }}
      />
      <div className="profile-styles">
        <h3>Стиль аватара</h3>
        <div className="profile-presets">
          {presets.map(({ name, src }) => (
            <button
              key={name}
              aria-label={name}
              title={name}
              disabled={busy}
              onClick={() => change(async () => (src ? cropAvatar(src) : null))}
            >
              {src ? <img src={src} alt="" /> : initial}
            </button>
          ))}
          {image && (
            <button
              className="profile-remove"
              disabled={busy}
              onClick={() => change(async () => null)}
            >
              Удалить фото
            </button>
          )}
        </div>
      </div>
      {message && (
        <p role="status" className="profile-feedback">
          {message}
        </p>
      )}
      <AccountDevices devices={session.devices} />
      <div className="profile-actions">
        <button
          className="text-button"
          disabled={busy}
          onClick={() => void run(logout)}
        >
          Выйти из аккаунта
        </button>
      </div>
    </div>
  );
}
