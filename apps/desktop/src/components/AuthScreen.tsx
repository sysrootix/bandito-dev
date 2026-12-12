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
  Check,
  ChevronDown,
  ChevronRight,
  Eye,
  EyeOff,
  KeyRound,
  LoaderCircle,
  Settings2,
  ShieldCheck,
  GitBranch,
  Layers3,
  Laptop,
  Smartphone,
} from "lucide-react";
import { avatarSource } from "../lib/avatar";
import emblem from "../assets/bandito-avatar.png";
import { APP_NAME, DEFAULT_CLOUD_SERVER } from "../config/brand";
import { backend, isDesktop } from "../lib/backend";
import { formatLocaleTag, getLocale, t, useI18n } from "../lib/i18n";
import { getSoundPack, playSound, setSoundPack } from "../lib/sound";
import type { CloudSessionStatus } from "../lib/model";
import { errorMessage } from "./shared";
import "./auth.css";
import "./auth-screen.css";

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
  const { t } = useI18n();
  return (
    <div className="protection-device-group">
      <h3>{t("auth.devicesTitle")}</h3>
      {!devices.length && <small>{t("auth.devicesEmpty")}</small>}
      <ul className="protection-devices" aria-label={t("auth.devicesTitle")}>
        {devices.map((device, index) => (
          <li key={device.created_at + device.device_name + index}>
            {/ios|iphone|android/i.test(device.platform) ? (
              <Smartphone size={14} />
            ) : (
              <Laptop size={14} />
            )}
            <span>
              {device.device_name || device.platform || t("auth.deviceFallback")}
            </span>
            {device.is_current && <small>{t("auth.deviceCurrent")}</small>}
          </li>
        ))}
      </ul>
    </div>
  );
}

const soundPacks = [
  ["soft", "auth.soundSoft"],
  ["mechanical", "auth.soundMechanical"],
  ["glass", "auth.soundGlass"],
  ["off", "auth.soundOff"],
] as const;

export function SoundPackSelector({ label }: { label: string }) {
  const name = useId();
  const { t } = useI18n();
  return (
    <fieldset className="profile-sound" data-sound-preview>
      <legend>{label}</legend>
      <div className="profile-sound-options">
        {soundPacks.map(([pack, labelKey]) => (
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
            <span>{t(labelKey)}</span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}

export function accountSyncLabel(session: CloudSessionStatus) {
  const locale = getLocale();
  return session.updated_at && Number.isFinite(Date.parse(session.updated_at))
    ? t("auth.syncLast", {
        time: new Date(session.updated_at).toLocaleString(
          formatLocaleTag(locale),
        ),
      })
    : t("auth.syncReady");
}

export function AccountButton({
  session,
  avatarUrl,
  onOpen,
}: {
  session: CloudSessionStatus;
  avatarUrl?: string | null;
  onOpen: () => void;
}) {
  const { t } = useI18n();
  const syncLabel = accountSyncLabel(session);
  const title = session.display_name || session.email || APP_NAME;
  const initial = Array.from(title)[0]?.toLocaleUpperCase();
  const image = avatarSource(avatarUrl);
  const portrait = image ? (
    <img src={image} alt="" className="account-avatar-img" />
  ) : (
    initial
  );

  return (
    <button
      className="vault-foot account-foot"
      aria-label={t("auth.accountProfileAria", { title })}
      onClick={onOpen}
    >
      <span className="account-foot-icon" aria-hidden="true">
        {portrait}
      </span>
      <span className="account-foot-copy">
        <strong>{title}</strong>
        <small>{session.email || t("auth.signedIn")}</small>
      </span>
      <span
        className="account-foot-status"
        aria-label={syncLabel}
        title={syncLabel}
      />
      <ChevronRight size={14} />
    </button>
  );
}

function useAuthAtmosphere() {
  const scene = useRef<HTMLElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    if (!scene.current || !canvas.current) return;
    const root = scene.current;
    const layer = canvas.current;
    const context = layer.getContext("2d");
    if (!context) return;
    const ctx = context;
    const hero = root.querySelector<HTMLElement>(".auth-showcase")!;
    const card = root.querySelector<HTMLElement>(".auth-content")!;
    const preference = window.matchMedia("(prefers-reduced-motion: reduce)");
    const spacing = 14;
    const tile = document.createElement("canvas");
    tile.width = tile.height = spacing * 2;
    const tileCtx = tile.getContext("2d")!;
    tileCtx.fillStyle = "rgba(196,173,140,0.14)";
    tileCtx.beginPath();
    tileCtx.arc(spacing, spacing, 1.5, 0, Math.PI * 2);
    tileCtx.fill();
    const grid = ctx.createPattern(tile, "repeat");
    grid?.setTransform(new DOMMatrix().scale(0.5));

    const particles = Array.from({ length: 22 }, () => ({
      x: Math.random(),
      y: Math.random(),
      phase: Math.random() * Math.PI * 2,
      radius: 0.7 + Math.random() * 1.15,
    }));
    let width = 0,
      height = 0,
      elapsed = 0,
      frame = 0,
      lastTime = 0;
    let tiltX = 0,
      tiltY = 0,
      targetX = 0,
      targetY = 0;
    let pointer: { x: number; y: number } | null = null;

    function paint(now: number) {
      if (preference.matches) clearMotion();
      const delta = lastTime ? Math.min(now - lastTime, 50) : 0;
      lastTime = now;
      elapsed += delta / 1000;
      frame = 0;
      ctx.clearRect(0, 0, width, height);
      if (grid) {
        ctx.fillStyle = grid;
        ctx.fillRect(0, 0, width, height);
      }
      if (pointer) {
        const reach = spacing * 9;
        const startX = Math.floor((pointer.x - reach) / spacing) * spacing;
        const startY = Math.floor((pointer.y - reach) / spacing) * spacing;
        const endX = Math.ceil((pointer.x + reach) / spacing) * spacing;
        const endY = Math.ceil((pointer.y + reach) / spacing) * spacing;
        ctx.clearRect(startX, startY, endX - startX, endY - startY);
        for (let x = startX + spacing / 2; x < endX; x += spacing) {
          for (let y = startY + spacing / 2; y < endY; y += spacing) {
            const dx = pointer.x - x;
            const dy = pointer.y - y;
            const strength = Math.max(0, 1 - Math.hypot(dx, dy) / reach);
            ctx.fillStyle = `rgba(196,173,140,${0.14 + strength * 0.42})`;
            ctx.beginPath();
            ctx.arc(
              x + dx * strength * 0.18,
              y + dy * strength * 0.18,
              0.75,
              0,
              2 * Math.PI,
            );
            ctx.fill();
          }
        }
      }
      const blend = 1 - Math.exp(-delta / 110);
      tiltX += (targetX - tiltX) * blend;
      tiltY += (targetY - tiltY) * blend;
      if (!preference.matches) {
        hero.style.setProperty("--rx", tiltX.toFixed(2) + "deg");
        hero.style.setProperty("--ry", tiltY.toFixed(2) + "deg");
      }
      particles.forEach(({ x, y, phase, radius }) => {
        const px = x * width + 17 * Math.sin(elapsed * 0.12 + phase);
        const py = y * height + 20 * Math.cos(elapsed * 0.1 + phase);
        const dx = pointer ? pointer.x - px : 0;
        const dy = pointer ? pointer.y - py : 0;
        const pull = pointer ? Math.max(0, 1 - Math.hypot(dx, dy) / 165) : 0;
        const alpha =
          0.32 + 0.12 * Math.sin(elapsed * 0.65 + phase) + pull * 0.5;
        ctx.fillStyle = `rgba(255,183,99,${alpha})`;
        ctx.beginPath();
        ctx.arc(
          px + dx * pull * 0.36,
          py + dy * pull * 0.36,
          radius + pull,
          0,
          2 * Math.PI,
        );
        ctx.fill();
      });
      if (!preference.matches && !document.hidden)
        frame = requestAnimationFrame(paint);
    }
    function restart() {
      cancelAnimationFrame(frame);
      lastTime = 0;
      if (!document.hidden) paint(performance.now());
    }
    function resize() {
      width = layer.clientWidth;
      height = layer.clientHeight;
      const scale = Math.min(window.devicePixelRatio || 1, 2);
      layer.width = Math.round(width * scale);
      layer.height = Math.round(height * scale);
      ctx.setTransform(scale, 0, 0, scale, 0, 0);
      restart();
    }
    function move(event: PointerEvent) {
      if (preference.matches || event.pointerType === "touch") return;
      const { clientX: x, clientY: y } = event;
      pointer = { x, y };
      root.style.setProperty("--sx", x + "px");
      root.style.setProperty("--sy", y + "px");
      const bounds = card.getBoundingClientRect();
      card.style.setProperty("--mx", x - bounds.left + "px");
      card.style.setProperty("--my", y - bounds.top + "px");
      hero.style.setProperty("--glow-x", 36 + (28 * x) / width + "%");
      hero.style.setProperty("--glow-y", 16 + (16 * y) / height + "%");
      targetX = (0.5 - y / height) * 6;
      targetY = (x / width - 0.5) * 6;
    }
    function reset() {
      hero.style.removeProperty("--glow-x");
      hero.style.removeProperty("--glow-y");
      pointer = null;
      targetX = targetY = 0;
      root.style.removeProperty("--sx");
      root.style.removeProperty("--sy");
      card.style.removeProperty("--mx");
      card.style.removeProperty("--my");
    }
    function clearMotion() {
      reset();
      tiltX = tiltY = 0;
      hero.style.removeProperty("--rx");
      hero.style.removeProperty("--ry");
    }
    const observer = new ResizeObserver(resize);
    observer.observe(layer);
    root.addEventListener("pointermove", move);
    root.addEventListener("pointerleave", reset);
    preference.addEventListener("change", restart);
    document.addEventListener("visibilitychange", restart);
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
      root.removeEventListener("pointermove", move);
      root.removeEventListener("pointerleave", reset);
      preference.removeEventListener("change", restart);
      document.removeEventListener("visibilitychange", restart);
    };
  }, []);
  return { scene, canvas };
}

export function AuthScreen({
  serverUrl,
  onAuthenticated,
}: {
  serverUrl: string;
  onAuthenticated: (session: CloudSessionStatus, registered: boolean) => void;
}) {
  const { t, tr } = useI18n();
  const { scene, canvas } = useAuthAtmosphere();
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
        setNotice({
          copied: true,
          text: t("auth.passwordGeneratedCopied"),
        });
      }
    } catch {
      if (request === generation.current) {
        input.focus();
        input.select();
        setNotice({
          copied: false,
          text: t("auth.passwordGeneratedManual"),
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
      if (field === "server") (form.elements.namedItem("server") as HTMLInputElement).closest("details")!.open = true;
      (form.elements.namedItem(field) as HTMLInputElement).focus();
    }
    const emailInput = form.elements.namedItem("username") as HTMLInputElement;
    const email = emailInput.value.trim();
    const password = passwordInput.current!.value;
    if (!emailInput.validity.valid || !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email))
      return reject("username", t("auth.errorInvalidEmail"));
    if (!password) return reject("password", t("auth.errorEmptyPassword"));
    if (register && Array.from(password).length < 8)
      return reject("password", t("auth.errorShortPassword"));
    if (register && new TextEncoder().encode(password).length > 1024)
      return reject("password", t("auth.errorLongPassword"));
    if (register && new TextEncoder().encode(name.trim()).length > 256)
      return reject("name", t("auth.errorLongName"));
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
      return reject("server", t("auth.errorInvalidServer"));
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
        : await backend.cloudLogin(address, email, password, String(new FormData(form).get("legacyPhrase") || "") || undefined);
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
      ref={scene}
      className={"auth-screen" + (isDesktop ? " auth-native" : "")}
      aria-labelledby={id + "-title"}
    >
      <canvas ref={canvas} className="auth-atmosphere" aria-hidden="true" />
      <div className="auth-layout">
        {isDesktop && <div className="auth-drag" data-tauri-drag-region />}
        <section className="auth-showcase" aria-label={APP_NAME}>
          <div className="auth-emblem" aria-hidden="true">
            <img src={emblem} alt="" />
          </div>
          <div className="auth-showcase-copy">
            <h2>{t("auth.showcaseHeadline")}</h2>
            <ul className="auth-capabilities">
              <li>
                <GitBranch />
                {t("auth.showcaseLocalGitHub")}
              </li>
              <li>
                <Layers3 />
                {t("auth.showcaseAgents")}
              </li>
              <li>
                <ShieldCheck />
                {t("auth.showcaseApps")}
              </li>
            </ul>
          </div>
          <p className="auth-devices">{t("auth.showcaseDevices")}</p>
        </section>
        <div className="auth-side">
          <div className="auth-content">
            <h1 id={id + "-title"}>{t("auth.title", { app: APP_NAME })}</h1>
            <p className="auth-intro">
              {isDesktop ? t("auth.introDesktop") : t("auth.introWeb")}
            </p>
            <div
              className={"auth-tabs" + (register ? " register" : "")}
              role="tablist"
              aria-label={t("auth.tabsLabel")}
              onKeyDown={moveTab}
              ref={tabs}
            >
              {[t("auth.tabSignIn"), t("auth.tabSignUp")].map(
                (label, index) => (
                  <button
                    key={index}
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
                ),
              )}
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
                <label htmlFor={id + "-email"}>{t("auth.emailLabel")}</label>
                <input
                  id={id + "-email"}
                  name="username"
                  type="email"
                  autoComplete={register ? "email" : "username"}
                  autoCapitalize="none"
                  spellCheck={false}
                  required
                  placeholder={t("auth.emailPlaceholder")}
                  {...fieldState("username")}
                />
                <div className="auth-password-label">
                  <label htmlFor={id + "-password"}>
                    {t("auth.passwordLabel")}
                  </label>
                  {register && (
                    <button
                      className="auth-generate"
                      type="button"
                      onClick={suggestPassword}
                    >
                      <KeyRound size={14} aria-hidden="true" />
                      {t("auth.passwordGenerate")}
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
                    placeholder={
                      register
                        ? t("auth.passwordPlaceholderNew")
                        : t("auth.passwordPlaceholderCurrent")
                    }
                    onChange={() => {
                      generation.current++;
                      setNotice(null);
                    }}
                    {...fieldState("password")}
                  />
                  <button
                    type="button"
                    aria-label={
                      visible
                        ? t("auth.passwordHide")
                        : t("auth.passwordShow")
                    }
                    onClick={() => setVisible(!visible)}
                  >
                    {visible ? <EyeOff size={17} /> : <Eye size={17} />}
                  </button>
                </div>
                {register && (
                  <div className="auth-name">
                    <label htmlFor={id + "-name"}>
                      {t("auth.nameLabel")}{" "}
                      <small>{t("auth.nameOptional")}</small>
                    </label>
                    <input
                      id={id + "-name"}
                      name="name"
                      autoComplete="nickname"
                      value={name}
                      placeholder={t("auth.namePlaceholder")}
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
                        ? t("auth.submitSignUpPending")
                        : t("auth.submitSignInPending")
                      : register
                        ? t("auth.submitSignUp")
                        : t("auth.submitSignIn")}
                  </span>
                  {pending ? (
                    <LoaderCircle className="auth-spinner" size={17} />
                  ) : (
                    <ArrowRight size={17} />
                  )}
                </button>
                {!register && <details className="auth-server" onToggle={e => {
                  if (!e.currentTarget.open) e.currentTarget.querySelector("input")!.value = "";
                }}>
                  <summary>{tr("Аккаунт до версии 1.3", "Account created before 1.3")}</summary>
                  <label htmlFor={id + "-phrase"}>{tr("Придумайте отдельную фразу для шифрования и используйте её на всех устройствах. Старый пароль передаётся серверу для входа.", "Choose a separate encryption phrase for all devices. Legacy sign-in sends the old password to the server.")}</label>
                  <input id={id + "-phrase"} name="legacyPhrase" type="password" autoComplete="off" placeholder={tr("От 12 символов", "12+ characters")} />
                </details>}
                <details className="auth-server">
                  <summary>
                    <Settings2 size={14} /> {t("auth.serverToggle")}{" "}
                    <ChevronDown size={13} />
                  </summary>
                  <label htmlFor={id + "-server"}>{t("auth.serverLabel")}</label>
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
          <ul className="auth-trust" aria-label={t("auth.trustLabel")}>
            <li>
              <ShieldCheck />
              {t("auth.trustEncryption")}
            </li>
            <li>
              <GitBranch />
              {t("auth.trustSync")}
            </li>
            <li>
              <Layers3 />
              {t("auth.trustAgents")}
            </li>
          </ul>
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
