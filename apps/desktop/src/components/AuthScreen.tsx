import {
  useLayoutEffect,
  useId,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
} from "react";
import {
  ArrowRight,
  ChevronDown,
  ChevronRight,
  Eye,
  EyeOff,
  LoaderCircle,
  Settings2,
  UserRound,
  X,
} from "lucide-react";
import artwork from "../assets/auth-artwork.jpg";
import { APP_NAME, DEFAULT_CLOUD_SERVER } from "../config/brand";
import { backend, isDesktop } from "../lib/backend";
import type { CloudSessionStatus } from "../lib/model";
import { errorMessage, Mark } from "./shared";
import "./auth.css";

export function AccountButton({
  session,
  statusError,
  onClick,
}: {
  session: CloudSessionStatus | null;
  statusError: string;
  onClick: () => void;
}) {
  const syncLabel =
    session?.updated_at && Number.isFinite(Date.parse(session.updated_at))
      ? "Последняя синхронизация · " +
        new Date(session.updated_at).toLocaleString("ru")
      : "Готово к синхронизации";
  let title = `Аккаунт ${APP_NAME}`;
  let subtitle = statusError ? "Проверить подключение" : "Проверяем аккаунт…";
  if (session?.signed_in) {
    title = session.display_name || session.email || APP_NAME;
    subtitle = session.email || "Вход выполнен";
  } else if (session) {
    title = `Войти в аккаунт ${APP_NAME}`;
    subtitle = "Синхронизация устройств";
  }
  return (
    <button
      className="vault-foot account-foot"
      onClick={onClick}
      disabled={!session && !statusError}
    >
      <span
        className={
          "account-foot-icon" + (session?.signed_in ? " signed-in" : "")
        }
        aria-hidden="true"
      >
        {session?.signed_in ? (
          Array.from(title)[0]?.toLocaleUpperCase()
        ) : (
          <UserRound size={18} />
        )}
      </span>
      <span className="account-foot-copy">
        <strong>{title}</strong>
        <small>{subtitle}</small>
      </span>
      {session?.signed_in && (
        <span
          className="account-foot-status"
          aria-label={syncLabel}
          title={syncLabel}
        />
      )}
      <ChevronRight size={14} />
    </button>
  );
}

export function AuthScreen({
  serverUrl,
  close,
  onAuthenticated,
}: {
  serverUrl: string;
  close: () => void;
  onAuthenticated: (session: CloudSessionStatus) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const tabs = useRef<HTMLDivElement>(null);
  const submitting = useRef(false);
  const id = useId();
  const [register, setRegister] = useState(false);
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [name, setName] = useState("");
  const [visible, setVisible] = useState(false);
  const [server, setServer] = useState(serverUrl || DEFAULT_CLOUD_SERVER);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [invalid, setInvalid] = useState("");

  useLayoutEffect(() => {
    const element = dialog.current!;
    element.showModal();
    element.focus({ preventScroll: true });
    return () => element.close();
  }, []);

  function selectMode(next: boolean) {
    if (next === register || submitting.current) return;
    setRegister(next);
    setPassword("");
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
  function dismiss() {
    if (!submitting.current) close();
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
    const emailInput = form.elements.namedItem("email") as HTMLInputElement;
    if (
      !emailInput.validity.valid ||
      !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email.trim())
    )
      return reject("email", "Введите почту в формате name@example.com.");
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
            email.trim(),
            password,
            name.trim() || null,
          )
        : await backend.cloudLogin(address, email.trim(), password);
      onAuthenticated(session);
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
    <dialog
      ref={dialog}
      tabIndex={-1}
      className={"auth-screen" + (isDesktop ? " auth-native" : "")}
      aria-labelledby={id + "-title"}
      onCancel={(event) => {
        event.preventDefault();
        dismiss();
      }}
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
          <button
            className="auth-leave"
            type="button"
            onClick={dismiss}
            disabled={pending}
          >
            Продолжить локально <X size={15} />
          </button>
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
                  name="email"
                  type="email"
                  autoComplete="email"
                  autoCapitalize="none"
                  spellCheck={false}
                  required
                  value={email}
                  onChange={(e) => setEmail(e.target.value)}
                  placeholder="name@example.com"
                  {...fieldState("email")}
                />
                <label htmlFor={id + "-password"}>Пароль</label>
                <div className="auth-password">
                  <input
                    id={id + "-password"}
                    name="password"
                    type={visible ? "text" : "password"}
                    required
                    autoComplete={
                      register ? "new-password" : "current-password"
                    }
                    value={password}
                    placeholder={register ? "От 8 символов" : "Введите пароль"}
                    onChange={(e) => setPassword(e.target.value)}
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
    </dialog>
  );
}
