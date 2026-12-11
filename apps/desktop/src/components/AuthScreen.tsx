import {
  useEffect,
  useId,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
} from "react";
import {
  ArrowRight,
  Camera,
  Check,
  ChevronDown,
  ChevronRight,
  Eye,
  EyeOff,
  KeyRound,
  LoaderCircle,
  Settings2,
  Laptop,
  Smartphone,
} from "lucide-react";
import mascot from "../assets/bandito-avatar.png";
import silverMascot from "../assets/bandito-avatar-silver.jpg";
import {
  avatarAccept,
  avatarSource,
  cropAvatar,
  readAvatarFile,
} from "../lib/avatar";
import artwork from "../assets/auth-artwork.jpg";
import { APP_NAME, DEFAULT_CLOUD_SERVER } from "../config/brand";
import { backend, isDesktop } from "../lib/backend";
import { getSoundPack, playSound, setSoundPack } from "../lib/sound";
import type { CloudSessionStatus } from "../lib/model";
import { errorMessage, Mark, Modal } from "./shared";
import "./auth.css";

function generatePassword() {
  const alphabet =
    "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
  const bytes = new Uint8Array(24);
  // Reject the partial last range so every character has the same probability.
  const limit = 256 - (256 % alphabet.length);
  while (true) {
    let password = "";
    while (password.length < 16) {
      window.crypto.getRandomValues(bytes);
      for (const byte of bytes) {
        if (byte < limit) password += alphabet[byte % alphabet.length];
        if (password.length === 16) break;
      }
    }
    if (
      /[a-z]/.test(password) &&
      /[A-Z]/.test(password) &&
      /[0-9]/.test(password)
    ) {
      return password.match(/.{4}/g)!.join("-");
    }
  }
}

export function AccountDevices({
  devices,
}: Pick<CloudSessionStatus, "devices">) {
  if (!devices.length) return null;
  return (
    <div className="protection-device-group">
      <h3>Устройства аккаунта</h3>
      <ul className="protection-devices" aria-label="Устройства аккаунта">
        {devices.map((device, index) => (
          <li key={device.created_at + device.device_name + index}>
            {/ios|iphone|android/i.test(device.platform) ? (
              <Smartphone size={14} />
            ) : (
              <Laptop size={14} />
            )}
            <span>{device.device_name || device.platform || "Устройство"}</span>
            {device.is_current && <small>текущее</small>}
          </li>
        ))}
      </ul>
    </div>
  );
}

const soundPacks = [
  ["soft", "Мягкий"],
  ["mechanical", "Механика"],
  ["glass", "Стекло"],
  ["off", "Выкл"],
] as const;

export function SoundPackSelector({ label }: { label: string }) {
  const name = useId();
  return (
    <fieldset className="profile-sound" data-sound-preview>
      <legend>{label}</legend>
      <div className="profile-sound-options">
        {soundPacks.map(([pack, label]) => (
          <label key={pack}>
            <input
              name={name}
              type="radio"
              defaultChecked={getSoundPack() === pack}
              onClick={() => {
                setSoundPack(pack);
                playSound();
              }}
            />
            <span>{label}</span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}

const presets = [
  { name: "Янтарный енот", src: mascot },
  { name: "Серебряный енот", src: silverMascot },
  { name: "Инициалы", src: null },
] as const;

export function accountSyncLabel(session: CloudSessionStatus) {
  return session.updated_at && Number.isFinite(Date.parse(session.updated_at))
    ? "Последняя синхронизация · " +
        new Date(session.updated_at).toLocaleString("ru")
    : "Готово к синхронизации";
}

export function AccountButton({
  session,
  avatarUrl,
  onAvatarChange,
  cloudSync,
  openProtection,
  logout,
}: {
  session: CloudSessionStatus;
  avatarUrl?: string | null;
  onAvatarChange: (dataUrl: string | null) => Promise<boolean>;
  cloudSync?: () => Promise<void>;
  openProtection: () => void;
  logout: () => Promise<void>;
}) {
  const [open, setOpen] = useState(false);
  const [pending, setPending] = useState(false);
  const [message, setMessage] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const locked = useRef(false);
  const syncLabel = accountSyncLabel(session);
  const title = session.display_name || session.email || APP_NAME;
  const initial = Array.from(title)[0]?.toLocaleUpperCase();
  const image = avatarSource(avatarUrl);
  const portrait = image ? (
    <img src={image} alt="" className="account-avatar-img" />
  ) : (
    initial
  );

  async function run(work: () => Promise<void>) {
    if (locked.current) return;
    locked.current = true;
    setPending(true);
    setMessage("");
    try {
      await work();
    } catch (cause) {
      setMessage(errorMessage(cause));
    } finally {
      locked.current = false;
      setPending(false);
    }
  }
  function change(load: () => Promise<string | null>) {
    void run(async () => {
      const value = await load();
      if (!(await onAvatarChange(value)))
        throw new Error("Фото не сохранено. Попробуйте ещё раз.");
      setMessage(value ? "Фото сохранено" : "Установлены инициалы");
      void cloudSync?.().catch(() => {});
    });
  }

  return (
    <>
      <button
        className="vault-foot account-foot"
        aria-haspopup="dialog"
        aria-label={"Профиль аккаунта · " + title}
        onClick={() => {
          setMessage("");
          setOpen(true);
        }}
      >
        <span className="account-foot-icon" aria-hidden="true">
          {portrait}
        </span>
        <span className="account-foot-copy">
          <strong>{title}</strong>
          <small>{session.email || "Вход выполнен"}</small>
        </span>
        <span
          className="account-foot-status"
          aria-label={syncLabel}
          title={syncLabel}
        />
        <ChevronRight size={14} />
      </button>
      {open && (
        <Modal
          title="Профиль аккаунта"
          close={() => {
            if (!locked.current) setOpen(false);
          }}
        >
          <div className="profile-content" aria-busy={pending}>
            <div className="profile-person">
              <button
                className="profile-portrait"
                aria-label="Изменить фото профиля"
                disabled={pending}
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
                  disabled={pending}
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
              <h3>Или выберите стиль</h3>
              <div className="profile-presets">
                {presets.map(({ name, src }) => (
                  <button
                    key={name}
                    aria-label={name}
                    title={name}
                    disabled={pending}
                    onClick={() =>
                      change(async () => (src ? cropAvatar(src) : null))
                    }
                  >
                    {src ? <img src={src} alt="" /> : initial}
                  </button>
                ))}
                {image && (
                  <button
                    className="profile-remove"
                    disabled={pending}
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
            <SoundPackSelector label="Звук интерфейса" />
            <AccountDevices devices={session.devices} />
            <div className="profile-actions">
              <button
                className="pill"
                disabled={pending}
                onClick={() => {
                  setOpen(false);
                  openProtection();
                }}
              >
                Перейти к защите
              </button>
              <button
                className="text-button"
                disabled={pending}
                onClick={() => void run(logout)}
              >
                Выйти из аккаунта
              </button>
            </div>
          </div>
        </Modal>
      )}
    </>
  );
}

export function AuthScreen({
  serverUrl,
  onAuthenticated,
}: {
  serverUrl: string;
  onAuthenticated: (session: CloudSessionStatus, registered: boolean) => void;
}) {
  const tabs = useRef<HTMLDivElement>(null);
  const submitting = useRef(false);
  const id = useId();
  const [register, setRegister] = useState(false);
  const passwordInput = useRef<HTMLInputElement>(null);
  const generation = useRef(0);
  const [notice, setNotice] = useState<{
    text: string;
    copied: boolean;
  } | null>(null);
  const [name, setName] = useState("");
  const [visible, setVisible] = useState(false);
  const [server, setServer] = useState(serverUrl || DEFAULT_CLOUD_SERVER);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [invalid, setInvalid] = useState("");

  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(null), 6000);
    return () => window.clearTimeout(timer);
  }, [notice]);

  function selectMode(next: boolean) {
    if (next === register || submitting.current) return;
    setRegister(next);
    generation.current++;
    setNotice(null);
    setVisible(false);
    setError("");
    setInvalid("");
  }
  function moveTab(event: KeyboardEvent<HTMLDivElement>) {
    if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
    event.preventDefault();
    const next = event.key === "End" || (event.key !== "Home" && !register);
    selectMode(next);
    tabs.current
      ?.querySelectorAll<HTMLButtonElement>('[role="tab"]')
      [Number(next)]?.focus();
  }
  async function suggestPassword() {
    const input = passwordInput.current;
    if (!register || submitting.current || !input) return;
    const request = ++generation.current;
    const password = generatePassword();
    input.value = password;
    setVisible(true);
    setError("");
    setInvalid("");
    try {
      await navigator.clipboard.writeText(password);
      if (request === generation.current) {
        setNotice({ copied: true, text: "Надёжный пароль создан и скопирован" });
      }
    } catch {
      if (request === generation.current) {
        input.focus();
        input.select();
        setNotice({
          copied: false,
          text: "Пароль создан. Скопируйте его из поля вручную.",
        });
      }
    }
  }
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting.current) return;
    const form = event.currentTarget;
    function reject(field: string, message: string) {
      setInvalid(field);
      setError(message);
      if (field === "server") form.querySelector("details")!.open = true;
      (form.elements.namedItem(field) as HTMLInputElement).focus();
    }
    const emailInput = form.elements.namedItem("username") as HTMLInputElement;
    const email = emailInput.value.trim();
    const password = passwordInput.current!.value;
    if (
      !emailInput.validity.valid ||
      !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)
    )
      return reject("username", "Введите почту в формате name@example.com.");
    if (!password) return reject("password", "Введите пароль.");
    if (register && Array.from(password).length < 8)
      return reject(
        "password",
        "Для регистрации нужен пароль из 8 символов или длиннее.",
      );
    if (register && new TextEncoder().encode(password).length > 1024)
      return reject("password", "Пароль слишком длинный.");
    if (register && new TextEncoder().encode(name.trim()).length > 256)
      return reject("name", "Сократите имя профиля.");
    const address = server.trim() || DEFAULT_CLOUD_SERVER;
    try {
      const url = new URL(address);
      if (
        (url.protocol !== "https:" &&
          !(
            url.protocol === "http:" &&
            ["localhost", "127.0.0.1", "[::1]"].includes(url.hostname)
          )) ||
        url.username ||
        url.password ||
        url.pathname !== "/" ||
        url.search ||
        url.hash
      )
        throw new Error();
    } catch {
      return reject(
        "server",
        "Укажите HTTPS-адрес сервера. Для локального сервера подойдёт HTTP.",
      );
    }
    submitting.current = true;
    setPending(true);
    setError("");
    setInvalid("");
    try {
      const session = register
        ? await backend.cloudRegister(
            address,
            email,
            password,
            name.trim() || null,
          )
        : await backend.cloudLogin(address, email, password);
      onAuthenticated(session, register);
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      submitting.current = false;
      setPending(false);
    }
  }
  const fieldState = (field: string) => ({
    "aria-invalid": invalid === field || undefined,
    "aria-describedby": invalid === field ? id + "-error" : undefined,
  });
  return (
    <main
      className={"auth-screen" + (isDesktop ? " auth-native" : "")}
      aria-labelledby={id + "-title"}
    >
      <div className="auth-layout">
        {isDesktop && <div className="auth-drag" data-tauri-drag-region />}
        <section className="auth-showcase" aria-label={APP_NAME}>
          <img className="auth-artwork" alt="" src={artwork} />
          <div className="auth-brand">
            <Mark size={31} />
            <span>{APP_NAME}</span>
          </div>
          <div className="auth-showcase-copy">
            <h2>
              Одна память <br />
              на всех ваших <br />
              устройствах
            </h2>
            <p className="auth-devices">
              <i aria-hidden="true" /> MacBook · iPhone · Windows · Cloud
            </p>
          </div>
        </section>
        <div className="auth-side">
          <div className="auth-content">
            <h1 id={id + "-title"}>
              Аккаунт {APP_NAME}
            </h1>
            <p className="auth-intro">
              {isDesktop
                ? "Войдите, чтобы синхронизировать заметки и задачи."
                : "В браузере аккаунт работает в деморежиме до закрытия страницы."}
            </p>
            <div
              className={"auth-tabs" + (register ? " register" : "")}
              role="tablist"
              aria-label="Аккаунт"
              onKeyDown={moveTab}
              ref={tabs}
            >
              {["Вход", "Регистрация"].map((label, index) => (
                <button
                  key={label}
                  type="button"
                  role="tab"
                  id={id + "-tab-" + index}
                  aria-selected={Number(register) === index}
                  aria-controls={id + "-panel"}
                  tabIndex={Number(register) === index ? 0 : -1}
                  disabled={pending}
                  onClick={() => selectMode(index === 1)}
                >
                  {label}
                </button>
              ))}
            </div>
            <form
              noValidate
              method="post"
              autoComplete="on"
              onSubmit={submit}
              onInput={() => {
                setError("");
                setInvalid("");
              }}
              role="tabpanel"
              id={id + "-panel"}
              aria-labelledby={id + "-tab-" + Number(register)}
            >
              <fieldset disabled={pending} aria-busy={pending}>
                <label htmlFor={id + "-email"}>Почта</label>
                <input
                  id={id + "-email"}
                  name="username"
                  type="email"
                  autoComplete={register ? "email" : "username"}
                  autoCapitalize="none"
                  spellCheck={false}
                  required
                  placeholder="name@example.com"
                  {...fieldState("username")}
                />
                <div className="auth-password-label">
                  <label htmlFor={id + "-password"}>Пароль</label>
                  {register && (
                    <button
                      className="auth-generate"
                      type="button"
                      onClick={suggestPassword}
                    >
                      <KeyRound size={14} aria-hidden="true" />
                      Сгенерировать пароль
                    </button>
                  )}
                </div>
                <div className="auth-password">
                  <input
                    key={register ? "new-password" : "current-password"}
                    ref={passwordInput}
                    id={id + "-password"}
                    name="password"
                    type={visible ? "text" : "password"}
                    required
                    autoComplete={
                      register ? "new-password" : "current-password"
                    }
                    placeholder={register ? "От 8 символов" : "Введите пароль"}
                    onChange={() => {
                      generation.current++;
                      setNotice(null);
                    }}
                    {...fieldState("password")}
                  />
                  <button
                    type="button"
                    aria-label={visible ? "Скрыть пароль" : "Показать пароль"}
                    onClick={() => setVisible(!visible)}
                  >
                    {visible ? <EyeOff size={17} /> : <Eye size={17} />}
                  </button>
                </div>
                {register && (
                  <div className="auth-name">
                    <label htmlFor={id + "-name"}>
                      Имя <small>по желанию</small>
                    </label>
                    <input
                      id={id + "-name"}
                      name="name"
                      autoComplete="nickname"
                      value={name}
                      placeholder="Как к вам обращаться"
                      onChange={(e) => setName(e.target.value)}
                      {...fieldState("name")}
                    />
                  </div>
                )}
                {error && (
                  <p role="alert" className="auth-error" id={id + "-error"}>
                    {error}
                  </p>
                )}
                <button className="auth-submit" type="submit">
                  <span>
                    {pending
                      ? register
                        ? "Создаём аккаунт…"
                        : "Входим…"
                      : register
                        ? "Создать аккаунт"
                        : "Войти"}
                  </span>
                  {pending ? (
                    <LoaderCircle className="auth-spinner" size={17} />
                  ) : (
                    <ArrowRight size={17} />
                  )}
                </button>
                <details className="auth-server">
                  <summary>
                    <Settings2 size={14} /> Изменить адрес сервера{" "}
                    <ChevronDown size={13} />
                  </summary>
                  <label htmlFor={id + "-server"}>Адрес сервера</label>
                  <input
                    type="url"
                    id={id + "-server"}
                    name="server"
                    autoCapitalize="none"
                    spellCheck={false}
                    placeholder={DEFAULT_CLOUD_SERVER}
                    value={server}
                    onChange={(e) => setServer(e.target.value)}
                    {...fieldState("server")}
                  />
                </details>
              </fieldset>
            </form>
          </div>
        </div>
      </div>
      {notice && (
        <div className="toast auth-notice" role="status">
          {notice.copied && <Check size={16} aria-hidden="true" />}
          {notice.text}
        </div>
      )}
    </main>
  );
}
