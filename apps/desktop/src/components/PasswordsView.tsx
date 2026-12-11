import { invoke } from "@tauri-apps/api/core";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type FormEvent,
} from "react";
import {
  ArrowLeft,
  ArrowUpRight,
  CircleAlert,
  FileSpreadsheet,
  FolderOpen,
  Globe2,
  Shield,
  Copy,
  Dices,
  Eye,
  EyeOff,
  FileInput,
  Fingerprint,
  KeyRound,
  LockKeyhole,
  Pencil,
  Plus,
  Search,
  ShieldCheck,
  Trash2,
  X,
} from "lucide-react";
import { APP_NAME } from "../config/brand";
import { backend, isDesktop } from "../lib/backend";
import { IconButton, Modal, Toggle } from "./shared";
import { bulkUpdatePasswords, getPasswordTotp } from "../lib/passwords";
import { createPasswordFocusGuard } from "./passwordFocus";
import "./passwords.css";

type Category = "website" | "server" | "api";
type Filter = "all" | Category | "agents";
type Summary = {
  id: string;
  title: string;
  serviceUrl: string;
  username: string;
  category: Category;
  hasTotp?: boolean | null;
  allowAgents: boolean;
  updatedAt: string;
};
type Secret = { password: string; notes: string };
type Draft = Omit<Summary, "updatedAt" | "id" | "hasTotp"> & {
  id?: string;
  expectedUpdatedAt?: string;
} & Secret;
type Imported = {
  formatDetected: string;
  importedCount: number;
  skippedDuplicates: number;
  failedRows: number;
  failedFiles?: number;
};

const t = (ru: string, en: string) =>
  document.documentElement.lang.startsWith("en") ? en : ru;
const categories = {
  website: {
    title: t("Сайт", "Website"),
    plural: t("Сайты", "Websites"),
  },
  server: {
    title: t("Сервер", "Server"),
    plural: t("Серверы", "Servers"),
  },
  api: {
    title: t("Ключ / Токен", "Key / Token"),
    plural: t("Ключи / Токены", "Keys / Tokens"),
  },
};
const filters = [
  ["all", t("Все", "All")],
  ["website", categories.website.plural],
  ["server", categories.server.plural],
  ["api", t("Ключи", "Keys")],
  ["agents", t("Для AI", "For AI")],
] as const;
const accessTitle = t("Доступ для AI-агентов (MCP)", "AI agent access (MCP)");
const accessDescription = t(
  `Если включено, подключённые Codex, Claude и Gemini смогут получить этот логин и пароль через ${APP_NAME} MCP. Вместе с ними агенты получат заметки этой записи.`,
  `When enabled, connected Codex, Claude and Gemini agents can retrieve this login and password through ${APP_NAME} MCP. They will also receive the notes on this entry.`,
);
const blank: Draft = {
  title: "",
  serviceUrl: "",
  username: "",
  category: "website",
  password: "",
  notes: "",
  allowAgents: false,
};
const sources = {
  apple: {
    icon: KeyRound,
    label: t("Apple Пароли", "Apple Passwords"),
    steps: [
      t(
        "Откройте «Пароли» на Mac и разблокируйте приложение.",
        "Open Passwords on your Mac and unlock it.",
      ),
      t(
        "В меню «Файл» выберите экспорт всех паролей и сохраните CSV.",
        "Choose Export All Passwords from the File menu and save the CSV.",
      ),
      t(
        "Выберите сохранённый CSV для импорта.",
        "Select the exported CSV to import it.",
      ),
    ],
  },
  bitwarden: {
    icon: Shield,
    label: "Bitwarden",
    steps: [
      t(
        "Разблокируйте Bitwarden и откройте экспорт хранилища.",
        "Unlock Bitwarden and open Export vault.",
      ),
      t(
        "Выберите CSV или JSON без шифрования и сохраните файл.",
        "Choose CSV or unencrypted JSON and save the export.",
      ),
      t(
        "Выберите экспортированный файл для импорта.",
        "Select the exported file to import it.",
      ),
    ],
  },
  "1password": {
    icon: LockKeyhole,
    label: "1Password",
    steps: [
      t(
        "Откройте 1Password на компьютере и разблокируйте хранилище.",
        "Open the 1Password desktop app and unlock your vault.",
      ),
      t(
        "В меню «Файл» выберите экспорт, затем формат CSV.",
        "Choose Export from the File menu, then choose CSV.",
      ),
      t(
        "Сохраните CSV и выберите его для импорта.",
        "Save the CSV and select it to import.",
      ),
    ],
  },
  chrome: {
    icon: Globe2,
    label: t("Chrome / Браузер", "Chrome / Browser"),
    steps: [
      t(
        "Откройте менеджер паролей в настройках браузера.",
        "Open the password manager in your browser settings.",
      ),
      t(
        "Выберите экспорт паролей и подтвердите сохранение CSV.",
        "Choose to export passwords and confirm the CSV download.",
      ),
      t(
        "Выберите этот CSV для импорта.",
        "Select the CSV to import your logins.",
      ),
    ],
  },
  env: {
    icon: KeyRound,
    label: "Brain / .env",
    steps: [
      t(
        "Выберите файл .env или ключ .sops.json из ~/brain/secrets/kv. Из папки можно импортировать также ключи в JSON, YAML и текстовых файлах.",
        "Choose an .env file or a .sops.json key from ~/brain/secrets/kv. Folder import also supports JSON, YAML and plaintext key files.",
      ),
      t(
        "Для ключей Brain нужен установленный brain-secret. Чтобы увидеть .env в Finder, нажмите ⌘⇧.",
        "Brain keys require the installed brain-secret tool. Press ⌘⇧. in Finder to show .env files.",
      ),
    ],
  },
  folder: {
    icon: FolderOpen,
    label: t("Папка экспортов", "Export folder"),
    steps: [
      t(
        "Выберите папку с экспортами паролей CSV или JSON. В импорт войдут и файлы из подпапок.",
        "Choose a folder of CSV or JSON password exports. Files in subfolders are included.",
      ),
    ],
  },
  generic: {
    icon: FileSpreadsheet,
    label: t("Другой CSV/JSON", "Other CSV/JSON"),
    steps: [
      t(
        "Откройте экспорт записей в своём менеджере паролей.",
        "Open the export option in your password manager.",
      ),
      t(
        "Сохраните CSV или JSON с полями логина, пароля и названия или URL.",
        "Save a CSV or JSON with username, password, and title or URL fields.",
      ),
      t(
        "Выберите файл. Формат будет определён автоматически.",
        "Select the file. Its format will be detected automatically.",
      ),
    ],
  },
};
type Source = keyof typeof sources;

function safeUrl(value: string) {
  if (!/^https:\/\//i.test(value) || /[\\\s]/.test(value)) return null;
  try {
    const url = new URL(value);
    return url.protocol === "https:" &&
      !url.username &&
      !url.password &&
      !value.split("/")[2].includes("@")
      ? url
      : null;
  } catch {
    return null;
  }
}

function generatePassword() {
  // Exactly 64 distinct characters, so each six-bit index is uniform.
  const alphabet =
    "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!#$%&*?";
  return Array.from(
    crypto.getRandomValues(new Uint8Array(24)),
    (byte) => alphabet[byte & 63],
  ).join("");
}

function Strength({ password }: { password: string }) {
  const distinct = new Set(password).size;
  const groups = [/[a-z]/, /[A-Z]/, /\d/, /[^a-zA-Z0-9]/].filter((pattern) =>
    pattern.test(password),
  ).length;
  const level =
    password.length >= 16 && distinct >= 9 && groups >= 3
      ? 3
      : password.length >= 12 && distinct >= 6
        ? 2
        : 1;
  const labels = [
    t("Слабый", "Weak"),
    t("Средний", "Fair"),
    t("Сильный", "Strong"),
  ];
  return (
    <div className={"pw-strength level-" + level}>
      <span aria-hidden="true">
        <i />
        <i />
        <i />
      </span>
      {t("Оценка пароля", "Estimated strength")} · {labels[level - 1]}
    </div>
  );
}

function Access({
  checked,
  change,
  disabled,
}: {
  checked: boolean;
  change: () => void;
  disabled?: boolean;
}) {
  return (
    <div className={"pw-access" + (checked ? " enabled" : "")}>
      <div>
        <ShieldCheck size={19} />
        <strong>{accessTitle}</strong>
        <Toggle
          label={accessTitle}
          checked={checked}
          onChange={change}
          disabled={disabled}
        />
      </div>
      <p>{accessDescription}</p>
    </div>
  );
}

const publicDomain = /^(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+[a-z]{2,63}$/i;

function serviceHostname(value: string) {
  const trimmed = value.trim();
  if (!trimmed || /[\\\s]/.test(trimmed)) return "";
  try {
    const url = new URL(
      /^https?:\/\//i.test(trimmed) ? trimmed : "https://" + trimmed,
    );
    return !url.username && !url.password ? url.hostname : "";
  } catch {
    return "";
  }
}

function Badge({ item }: { item: Summary }) {
  const title = item.title.trim();
  const host =
    serviceHostname(item.serviceUrl) || (publicDomain.test(title) ? title : "");
  const domain =
    publicDomain.test(host) &&
    !/\.(local|localhost|internal|lan|test|invalid|example)$/i.test(host)
      ? host
      : "";
  const [failedHost, setFailedHost] = useState("");
  const name = host.replace(/^www\./i, "") || title;
  return (
    <span className={"pw-badge " + item.category} aria-hidden="true">
      {domain && domain !== failedHost ? (
        <img
          alt=""
          width="28"
          height="28"
          loading="lazy"
          referrerPolicy="no-referrer"
          src={`https://www.google.com/s2/favicons?domain=${encodeURIComponent(domain)}&sz=64`}
          onError={() => setFailedHost(domain)}
        />
      ) : (
        Array.from(name)[0]?.toLocaleUpperCase() || "•"
      )}
    </span>
  );
}

function useHideOnBlur(hide: () => void) {
  useLayoutEffect(() => {
    const onVisibility = () => {
      if (document.hidden) hide();
    };
    window.addEventListener("blur", hide);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      window.removeEventListener("blur", hide);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [hide]);
}

function Editor({
  initial,
  close,
  saved,
}: {
  initial: Draft;
  close: () => void;
  saved: (item: Summary) => void;
}) {
  const [draft, setDraft] = useState(initial);
  const [shown, setShown] = useState(false);
  const [locked, setLocked] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const saving = useRef(false);
  const titleRef = useRef<HTMLInputElement>(null);
  const hide = useCallback(() => {
    setShown(false);
    setLocked(true);
  }, []);
  useHideOnBlur(hide);
  const change = <K extends keyof Draft>(key: K, value: Draft[K]) =>
    setDraft((prev) => ({ ...prev, [key]: value }));
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (saving.current || !draft.title.trim() || !draft.password) return;
    saving.current = true;
    setBusy(true);
    setError("");
    try {
      const input = {
        ...draft,
        title: draft.title.trim(),
        serviceUrl: draft.serviceUrl.trim(),
      };
      saved(await invoke<Summary>("save_password", { input }));
    } catch {
      setError(
        initial.id
          ? t(
              "Не удалось сохранить изменения. Если запись изменили в другом окне, закройте форму и откройте запись заново.",
              "Could not save changes. If the entry changed elsewhere, close this form and reopen the entry.",
            )
          : t(
              "Не удалось сохранить запись. Проверьте название, адрес и пароль.",
              "Could not save the entry. Check the title, URL and password.",
            ),
      );
    } finally {
      saving.current = false;
      setBusy(false);
    }
  }
  return (
    <Modal
      title={
        initial.id
          ? t("Редактировать пароль", "Edit password")
          : t("Новый пароль", "New password")
      }
      close={() => {
        if (!saving.current) close();
      }}
      initialFocus={titleRef}
    >
      {locked ? (
        <div className="pw-lock">
          <LockKeyhole />
          <p>{t("Черновик скрыт", "Draft hidden")}</p>
          <button className="pw-btn" onClick={() => setLocked(false)}>
            {t("Продолжить редактирование", "Resume editing")}
          </button>
        </div>
      ) : (
        <form onSubmit={submit} className="pw-form" autoComplete="off">
          <fieldset disabled={busy}>
            <label>
              {t("Название", "Title")}
              <input
                ref={titleRef}
                required
                value={draft.title}
                onChange={(e) => change("title", e.target.value)}
              />
            </label>
            <label>
              {t("Категория", "Category")}
              <select
                value={draft.category}
                onChange={(e) => change("category", e.target.value as Category)}
              >
                {Object.entries(categories).map(([value, { title }]) => (
                  <option key={value} value={value}>
                    {title}
                  </option>
                ))}
              </select>
            </label>
            <label>
              {t("Адрес сервиса", "Service URL")}
              <input
                placeholder="https://…"
                value={draft.serviceUrl}
                spellCheck={false}
                onChange={(e) => change("serviceUrl", e.target.value)}
              />
            </label>
            <label>
              {t("Логин", "Username")}
              <input
                value={draft.username}
                spellCheck={false}
                onChange={(e) => change("username", e.target.value)}
              />
            </label>
            <div className="pw-password-input">
              <label>
                {t("Пароль", "Password")}
                <input
                  required
                  value={draft.password}
                  type={shown ? "text" : "password"}
                  autoComplete="new-password"
                  spellCheck={false}
                  onChange={(e) => change("password", e.target.value)}
                />
              </label>
              <IconButton
                label={
                  shown
                    ? t("Скрыть пароль", "Hide password")
                    : t("Показать пароль", "Show password")
                }
                onClick={() => setShown(!shown)}
              >
                {shown ? <EyeOff size={16} /> : <Eye size={16} />}
              </IconButton>
            </div>
            <button
              className="pw-action"
              type="button"
              onClick={() => change("password", generatePassword())}
            >
              <Dices size={16} />
              {t("Сгенерировать надёжный пароль", "Generate a strong password")}
            </button>
            <label>
              {t("Заметки", "Notes")}
              <textarea
                rows={2}
                value={draft.notes}
                onChange={(e) => change("notes", e.target.value)}
              />
            </label>
            <Access
              checked={draft.allowAgents}
              change={() => change("allowAgents", !draft.allowAgents)}
            />
          </fieldset>
          {error && (
            <p role="alert" className="pw-error">
              {error}
            </p>
          )}
          <div className="pw-actions">
            <button
              className="pw-btn"
              type="button"
              disabled={busy}
              onClick={close}
            >
              {t("Отмена", "Cancel")}
            </button>
            <button
              className="pw-btn primary"
              disabled={busy || !draft.title.trim() || !draft.password}
            >
              {t("Сохранить", "Save")}
            </button>
          </div>
        </form>
      )}
    </Modal>
  );
}

function ImportDialog({
  close,
  imported,
}: {
  close: () => void;
  imported: () => void;
}) {
  const [source, setSource] = useState<Source>("apple");
  const [result, setResult] = useState<Imported | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const picking = useRef(false);
  async function pick(sourceHint: Source | "env-folder" = source) {
    if (picking.current) return;
    picking.current = true;
    setBusy(true);
    setError("");
    try {
      const summary = await invoke<Imported | null>(
        "pick_and_import_passwords",
        { sourceHint },
      );
      if (summary) {
        setResult(summary);
        imported();
      }
    } catch (error) {
      setError(
        typeof error === "string" && (source === "env" || source === "folder") ? error : t(
          "Не удалось импортировать файл. Проверьте формат экспорта и повторите попытку.",
          "Could not import the file. Check its format and try again.",
        ),
      );
    } finally {
      picking.current = false;
      setBusy(false);
    }
  }
  return (
    <Modal
      title={t("Импортировать пароли", "Import passwords")}
      close={() => {
        if (!picking.current) close();
      }}
    >
      <div className="pw-import">
        {result ? (
          <div role="status" className="pw-result">
            <ShieldCheck size={25} />
            <h3>{t("Импорт завершён", "Import complete")}</h3>
            <p>
              {t("Формат", "Format")} · {result.formatDetected}
            </p>
            <dl>
              {[
                [t("Добавлено", "Imported"), result.importedCount],
                [
                  t("Пропущено дубликатов", "Duplicates skipped"),
                  result.skippedDuplicates,
                ],
                [t("Строк с ошибками", "Invalid rows"), result.failedRows],
                ...(result.failedFiles === undefined ? [] : [
                  [t("Файлов с ошибками", "Invalid files"), result.failedFiles],
                ]),
              ].map(([label, count]) => (
                <div key={label}>
                  <dt>{label}</dt>
                  <dd>{count}</dd>
                </div>
              ))}
            </dl>
          </div>
        ) : (
          <>
            <fieldset className="pw-source-picker" disabled={busy}>
              <legend>
                {t("Откуда перенести пароли?", "Where are your passwords?")}
              </legend>
              <div>
                {Object.entries(sources).map(([key, { label, icon: Icon }]) => (
                  <label className="pw-source-card" key={key}>
                    <input
                      type="radio"
                      name="password-import-source"
                      value={key}
                      checked={key === source}
                      onChange={() => {
                        setSource(key as Source);
                        setError("");
                      }}
                    />
                    <Icon size={18} aria-hidden="true" />
                    <span>{label}</span>
                  </label>
                ))}
              </div>
            </fieldset>
            <ol>
              {sources[source].steps.map((step) => (
                <li key={step}>{step}</li>
              ))}
            </ol>
            {source === "apple" && (
              <button
                className="pw-action"
                disabled={busy}
                onClick={() =>
                  void invoke("open_apple_passwords_app").catch(() =>
                    setError(
                      t(
                        "Не удалось открыть «Пароли» Apple на этом устройстве.",
                        "Could not open Apple Passwords on this device.",
                      ),
                    ),
                  )
                }
              >
                {t("Открыть «Пароли» Apple ↗", "Open Apple Passwords ↗")}
              </button>
            )}
          </>
        )}
        {source !== "env" && source !== "folder" && (
          <p className="pw-warning">
            <CircleAlert size={16} />
            {t(
              "После импорта не забудьте удалить временный CSV-файл из Загрузок",
              "After importing, remember to delete the temporary CSV file from Downloads.",
            )}
          </p>
        )}
        {error && (
          <p role="alert" className="pw-error">
            {error}
          </p>
        )}
        {result ? (
          <button className="pw-btn" onClick={close}>
            {t("Готово", "Done")}
          </button>
        ) : (
          <div className="pw-import-actions">
            <button
              className="pw-btn primary"
              disabled={busy}
              onClick={() => void pick()}
            >
              <FileInput size={16} />
              {busy
                ? t("Импортируем…", "Importing…")
                : source === "folder"
                  ? t("Выбрать папку (с подпапками)", "Choose folder (including subfolders)")
                  : source === "env"
                    ? t("Выбрать файл", "Choose file")
                    : t("Выбрать файл и импортировать", "Choose file and import")}
            </button>
            {source === "env" && (
              <button
                className="pw-btn"
                disabled={busy}
                onClick={() => void pick("env-folder")}
              >
                <FolderOpen size={16} />
                {t("Выбрать папку (с подпапками)", "Choose folder (including subfolders)")}
              </button>
            )}
          </div>
        )}
      </div>
    </Modal>
  );
}

function Detail({
  item,
  back,
  update,
  remove,
  refresh,
}: {
  refresh: () => void;
  item: Summary;
  back: () => void;
  update: (item: Summary) => Promise<void>;
  remove: (id: string) => void;
}) {
  const [shownPassword, setShownPassword] = useState<string | null>(null);
  const [totp, setTotp] = useState<Awaited<
    ReturnType<typeof getPasswordTotp>
  > | null>(null);
  const [missingTotp, setMissingTotp] = useState(false);
  const [now, setNow] = useState(() => Math.floor(Date.now() / 1000));
  const [shownNotes, setShownNotes] = useState<string | null>(null);
  const [edit, setEdit] = useState<Draft | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState<
    "password" | "notes" | "edit" | "totp" | null
  >(null);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const revision = useRef(0);
  const authenticatingRef = useRef(createPasswordFocusGuard());
  const writing = useRef(false);
  type RevealPart = "password" | "notes" | "edit";
  const hide = useCallback(() => {
    authenticatingRef.current.reset();
    revision.current++;
    setLoading(null);
    setShownPassword(null);
    setShownNotes(null);
    setTotp(null);
  }, []);
  const focusLost = useCallback(() => {
    if (!authenticatingRef.current.active) hide();
  }, [hide]);
  useHideOnBlur(focusLost);
  useLayoutEffect(
    () => () => {
      authenticatingRef.current.reset();
      revision.current++;
    },
    [],
  );
  useEffect(() => {
    if (notice) {
      const timer = setTimeout(() => setNotice(""), 2500);
      return () => clearTimeout(timer);
    }
  }, [notice]);
  function displaySecret(part: RevealPart, secret: Secret, base: Summary) {
    if (part === "edit") {
      const {
        id,
        title,
        category,
        serviceUrl,
        username,
        allowAgents,
        updatedAt,
      } = base;
      setEdit({
        id,
        title,
        category,
        serviceUrl,
        username,
        allowAgents,
        expectedUpdatedAt: updatedAt,
        ...secret,
      });
    } else {
      setShownNotes(secret.notes);
      if (part === "password") setShownPassword(secret.password);
    }
  }
  async function reveal(part: RevealPart | "totp") {
    hide();
    const request = revision.current;
    const finish = authenticatingRef.current.begin();
    setError("");
    setLoading(part);
    let display: (() => void) | undefined;
    try {
      if (part === "totp") {
        const codes = await getPasswordTotp(item.id);
        display = () => {
          const second = Math.floor(Date.now() / 1000);
          if (!codes) {
            setMissingTotp(true);
            setNotice(
              t("У записи нет кода 2FA.", "This entry has no verification code."),
            );
          } else if (second < codes.hideAt) {
            setNow(second);
            setTotp(codes);
          }
        };
      } else {
        const secret = await invoke<Secret>("reveal_password", { id: item.id });
        display = () => displaySecret(part, secret, item);
      }
      if (request !== revision.current) return;
      if (part !== "edit" && !document.hidden && document.hasFocus()) {
        display();
        display = undefined;
      }
    } catch {
      if (request === revision.current)
        setError(t("Не удалось открыть запись.", "Could not open this entry."));
    } finally {
      finish(() => {
        if (document.hidden || !document.hasFocus()) hide();
        else display?.();
        setLoading(null);
      });
    }
  }
  useEffect(() => {
    if (!totp) return;
    const timer = window.setInterval(() => {
      const second = Math.floor(Date.now() / 1000);
      if (second >= totp.hideAt || second >= totp.nextValidUntil) setTotp(null);
      setNow(second);
    }, 200);
    return () => window.clearInterval(timer);
  }, [totp]);
  function currentCode(second: number) {
    if (!totp || second >= totp.hideAt || second >= totp.nextValidUntil)
      return null;
    return second < totp.validUntil
      ? { code: totp.code, seconds: totp.validUntil - second }
      : { code: totp.nextCode, seconds: totp.nextValidUntil - second };
  }
  const current = currentCode(now);
  async function copyCode() {
    const live = currentCode(Math.floor(Date.now() / 1000));
    if (!live) return;
    try {
      await navigator.clipboard.writeText(live.code);
      setNotice(t("Код скопирован", "Code copied"));
    } catch {
      setError(t("Не удалось скопировать код.", "Could not copy the code."));
    }
  }
  async function access() {
    if (writing.current) return;
    writing.current = true;
    setBusy(true);
    setError("");
    try {
      await invoke("set_password_agent_access", {
        id: item.id,
        allowAgents: !item.allowAgents,
      });
      await update({ ...item, allowAgents: !item.allowAgents });
    } catch {
      setError(
        t(
          "Не удалось изменить доступ агентов.",
          "Could not change agent access.",
        ),
      );
    } finally {
      writing.current = false;
      setBusy(false);
    }
  }
  async function drop() {
    if (writing.current) return;
    writing.current = true;
    setBusy(true);
    setError("");
    try {
      await invoke("delete_password", { id: item.id });
      remove(item.id);
    } catch {
      setDeleting(false);
      setError(t("Не удалось удалить запись.", "Could not delete this entry."));
    } finally {
      writing.current = false;
      setBusy(false);
    }
  }
  async function copy(password: boolean) {
    setError("");
    try {
      if (password) await invoke("copy_password", { id: item.id });
      else await navigator.clipboard.writeText(item.username);
      setNotice(
        password
          ? t("Пароль скопирован", "Password copied")
          : t("Логин скопирован", "Username copied"),
      );
    } catch {
      setError(
        t(
          "Не удалось скопировать в буфер обмена.",
          "Could not copy to clipboard.",
        ),
      );
    }
  }
  const url = safeUrl(item.serviceUrl);
  const date = new Date(item.updatedAt);
  const passwordLabel =
    shownPassword === null
      ? t("Показать пароль", "Show password")
      : t("Скрыть пароль", "Hide password");
  return (
    <article className="pw-detail">
      <button
        className="pw-back pw-action"
        onClick={() => {
          revision.current++;
          hide();
          setLoading(null);
          back();
        }}
      >
        <ArrowLeft size={16} />
        {t("К списку", "Back to list")}
      </button>
      <header className="pw-detail-head">
        <Badge item={item} />
        <div>
          <p>{categories[item.category].title}</p>
          <h2>{item.title}</h2>
        </div>
        <IconButton
          label={t("Редактировать запись", "Edit entry")}
          disabled={busy || loading !== null}
          onClick={() => void reveal("edit")}
        >
          <Pencil size={17} />
        </IconButton>
      </header>
      <div className="pw-card">
        {item.serviceUrl && (
          <div className="pw-field">
            <div>
              <small>{t("Адрес сервиса", "Service URL")}</small>
              {url ? (
                <button
                  className="pw-url"
                  title={url.href}
                  onClick={() =>
                    void backend
                      .openExternalUrl(url.href)
                      .catch(() =>
                        setError(
                          t(
                            "Не удалось открыть ссылку.",
                            "Could not open this link.",
                          ),
                        ),
                      )
                  }
                >
                  {url.host}
                  <ArrowUpRight size={15} />
                </button>
              ) : (
                <span className="selectable-text">{item.serviceUrl}</span>
              )}
            </div>
          </div>
        )}
        <div className="pw-field">
          <div>
            <small>{t("Логин", "Username")}</small>
            <span className="selectable-text">{item.username || "—"}</span>
          </div>
          <IconButton
            label={t("Скопировать логин", "Copy username")}
            disabled={!item.username}
            onClick={() => void copy(false)}
          >
            <Copy size={16} />
          </IconButton>
        </div>
        <div className="pw-field">
          <div>
            <small>{t("Пароль", "Password")}</small>
            <span
              className={
                shownPassword === null
                  ? "pw-masked"
                  : "pw-secret selectable-text"
              }
            >
              {shownPassword ?? "••••••••••••"}
            </span>
            {shownPassword !== null && <Strength password={shownPassword} />}
          </div>
          <IconButton
            label={passwordLabel}
            disabled={loading !== null}
            onClick={() =>
              shownPassword === null ? void reveal("password") : hide()
            }
          >
            {shownPassword === null ? <Eye size={17} /> : <EyeOff size={17} />}
          </IconButton>
          <IconButton
            label={t("Скопировать пароль", "Copy password")}
            onClick={() => void copy(true)}
          >
            <Copy size={16} />
          </IconButton>
        </div>
        {item.hasTotp !== false && !missingTotp && (
          <div className="pw-field">
            <div>
              <small>{t("Одноразовый код", "Verification code")}</small>
              {current ? (
                <span className="pw-totp selectable-text">{current.code}</span>
              ) : (
                <button
                  className="pw-action"
                  disabled={loading !== null}
                  onClick={() => void reveal("totp")}
                >
                  {item.hasTotp
                    ? t("Показать код", "Show code")
                    : t("Проверить 2FA", "Check for 2FA")}
                </button>
              )}
            </div>
            {current && (
              <>
                <span
                  className="pw-countdown"
                  aria-label={
                    t("Осталось секунд", "Seconds remaining") +
                    " " +
                    current.seconds
                  }
                >
                  <svg viewBox="0 0 32 32" aria-hidden="true">
                    <circle cx="16" cy="16" r="14" />
                    <circle
                      cx="16"
                      cy="16"
                      r="14"
                      pathLength="30"
                      strokeDasharray={`${Math.min(current.seconds, 30)} 30`}
                    />
                  </svg>
                  {current.seconds}
                </span>
                <IconButton
                  label={t("Скопировать код", "Copy code")}
                  onClick={() => void copyCode()}
                >
                  <Copy size={16} />
                </IconButton>
                <IconButton label={t("Скрыть код", "Hide code")} onClick={hide}>
                  <EyeOff size={16} />
                </IconButton>
              </>
            )}
          </div>
        )}
        <div className="pw-field">
          <div>
            <small>{t("Заметки", "Notes")}</small>
            {shownNotes === null ? (
              <button
                className="pw-action"
                disabled={loading !== null}
                onClick={() => void reveal("notes")}
              >
                {t("Показать заметки", "Show notes")}
              </button>
            ) : (
              <span className="pw-notes selectable-text">
                {shownNotes || t("Нет заметок", "No notes")}
              </span>
            )}
          </div>
          {shownNotes !== null && shownPassword === null && (
            <IconButton
              label={t("Скрыть заметки", "Hide notes")}
              onClick={() => setShownNotes(null)}
            >
              <EyeOff size={16} />
            </IconButton>
          )}
        </div>
      </div>
      <Access
        checked={item.allowAgents}
        disabled={busy || loading !== null}
        change={() => void access()}
      />
      <footer>
        {!Number.isNaN(date.getTime()) && (
          <small>
            {t("Обновлено", "Updated")}{" "}
            {date.toLocaleDateString(document.documentElement.lang, {
              day: "numeric",
              month: "long",
              year: "numeric",
            })}
          </small>
        )}
        <button
          className="pw-danger"
          disabled={busy}
          onClick={() => {
            revision.current++;
            setLoading(null);
            hide();
            setDeleting(true);
          }}
        >
          <Trash2 size={15} />
          {t("Удалить", "Delete")}
        </button>
      </footer>
      {notice && (
        <p className="pw-notice" role="status">
          {notice}
        </p>
      )}
      {error && (
        <p className="pw-error" role="alert">
          {error}
        </p>
      )}
      {edit && (
        <Editor
          initial={edit}
          close={() => {
            setEdit(null);
            refresh();
          }}
          saved={(saved) => {
            setEdit(null);
            update(saved);
          }}
        />
      )}
      {deleting && (
        <Modal
          title={t("Удалить пароль?", "Delete password?")}
          close={() => {
            if (!writing.current) setDeleting(false);
          }}
        >
          <p>
            {t(
              "Запись будет удалена без возможности восстановления.",
              "This entry will be permanently deleted.",
            )}{" "}
            «{item.title}».
          </p>
          <div className="pw-actions">
            <button
              className="pw-btn"
              disabled={busy}
              onClick={() => setDeleting(false)}
            >
              {t("Отмена", "Cancel")}
            </button>
            <button
              className="pw-btn destructive"
              disabled={busy}
              onClick={() => void drop()}
            >
              {t("Удалить пароль", "Delete password")}
            </button>
          </div>
        </Modal>
      )}
    </article>
  );
}

export default function PasswordsView({
  covered = false,
}: {
  covered?: boolean;
}) {
  const [items, setItems] = useState<Summary[]>([]);
  const [load, setLoad] = useState<"loading" | "ready" | "error">("loading");
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [checkedIds, setCheckedIds] = useState<Set<string>>(new Set());
  const [bulkAction, setBulkAction] = useState<
    "delete" | "allow_agents" | null
  >(null);
  const [bulkBusy, setBulkBusy] = useState(false);
  const [bulkError, setBulkError] = useState("");
  const bulkWriting = useRef(false);
  const [selectedId, setSelectedId] = useState("");
  const [compactDetail, setCompactDetail] = useState(false);
  const [dialog, setDialog] = useState<"add" | "import" | null>(null);
  const revision = useRef(0);
  const refresh = useCallback(async (background = false) => {
    const request = ++revision.current;
    if (!background) setLoad("loading");
    try {
      const rows = isDesktop ? await invoke<Summary[]>("list_passwords") : [];
      if (request === revision.current) {
        setItems(rows);
        setLoad("ready");
      }
    } catch {
      if (request === revision.current) setLoad("error");
    }
  }, []);
  useEffect(() => {
    void refresh();
    return () => {
      revision.current++;
    };
  }, [refresh]);
  function update(item: Summary) {
    setItems((current) => [
      ...current.filter((row) => row.id !== item.id),
      item,
    ]);
    return refresh(true);
  }
  const needle = query.trim().toLocaleLowerCase();
  const filtered = items
    .filter((item) => {
      const inCategory =
        filter === "all" ||
        (filter === "agents" ? item.allowAgents : item.category === filter);
      return (
        inCategory &&
        [item.title, item.serviceUrl, item.username].some((value) =>
          value.toLocaleLowerCase().includes(needle),
        )
      );
    })
    .sort((a, b) =>
      a.title.localeCompare(b.title, document.documentElement.lang),
    );
  const checked = filtered.filter((item) => checkedIds.has(item.id));
  function setChecked(ids: Set<string>) {
    setBulkError("");
    setCheckedIds(ids);
  }
  async function applyBulk(action: "delete" | "allow_agents" | "deny_agents") {
    if (bulkWriting.current || !checked.length) return;
    bulkWriting.current = true;
    setBulkBusy(true);
    setBulkError("");
    try {
      await bulkUpdatePasswords(
        checked.map((item) => item.id),
        action,
      );
      setCheckedIds(new Set());
      await refresh();
    } catch {
      setBulkError(
        t(
          "Не удалось применить действие к выбранным записям.",
          "Could not apply this action to the selected entries.",
        ),
      );
      await refresh(true);
    } finally {
      bulkWriting.current = false;
      setBulkBusy(false);
      setBulkAction(null);
    }
  }
  const selected =
    filtered.find((item) => item.id === selectedId) ?? filtered[0];
  const emptyLabel = items.length
    ? t("Ничего не найдено", "No matching entries")
    : t("Пока нет паролей", "No passwords yet");
  const searchInput = useRef<HTMLInputElement>(null);
  const searchLabel = t(
    "Поиск по сайту, сервису или логину…",
    "Search by site, service or username…",
  );
  return (
    <section
      className={"pw-view" + (compactDetail && selected ? " show-detail" : "")}
    >
      <aside className="pw-sidebar">
        <div className="pw-sidebar-head">
          <div className="pw-section-icon">
            <KeyRound size={15} />
          </div>
          <h1>{t("Пароли", "Passwords")}</h1>
          <span className="pw-count">{items.length}</span>
          <div className="pw-toolbar">
            <button
              className="pw-btn primary"
              disabled={!isDesktop}
              onClick={() => setDialog("add")}
            >
              <Plus size={15} />
              {t("Добавить", "Add")}
            </button>
            <button
              className="pw-btn"
              disabled={!isDesktop}
              onClick={() => setDialog("import")}
            >
              {t("Импорт", "Import")}
            </button>
          </div>
        </div>
        <div className="pw-search">
          <Search size={16} />
          <input
            ref={searchInput}
            type="search"
            aria-label={searchLabel}
            placeholder={searchLabel}
            value={query}
            disabled={bulkBusy}
            onChange={(e) => {
              setChecked(new Set());
              setQuery(e.target.value);
            }}
          />
          {query && (
            <button
              className="pw-search-clear"
              aria-label={t("Очистить поиск", "Clear search")}
              disabled={bulkBusy}
              onClick={() => {
                setChecked(new Set());
                setQuery("");
                searchInput.current?.focus();
              }}
            >
              <X size={14} />
            </button>
          )}
        </div>
        <div
          className="pw-filters"
          role="group"
          aria-label={t("Фильтры", "Filters")}
        >
          {filters.map(([id, label]) => (
            <button
              aria-pressed={filter === id}
              key={id}
              disabled={bulkBusy}
              onClick={() => {
                setChecked(new Set());
                setFilter(id);
              }}
            >
              {label}
            </button>
          ))}
        </div>
        {load === "error" ? (
          <div className="pw-list-status" role="alert">
            {t("Не удалось открыть хранилище.", "Could not open the vault.")}
            <button className="pw-action" onClick={() => void refresh()}>
              {t("Повторить", "Try again")}
            </button>
          </div>
        ) : load === "loading" ? (
          <p className="pw-list-status" role="status">
            {t("Открываем пароли…", "Opening passwords…")}
          </p>
        ) : (
          <>
            {filtered.length > 0 && (
              <label className="pw-select-all">
                <input
                  type="checkbox"
                  disabled={bulkBusy}
                  checked={checked.length === filtered.length}
                  ref={(input) => {
                    if (input)
                      input.indeterminate =
                        checked.length > 0 && checked.length < filtered.length;
                  }}
                  onChange={(e) =>
                    setChecked(
                      new Set(
                        e.target.checked ? filtered.map((row) => row.id) : [],
                      ),
                    )
                  }
                />
                {t("Выбрать все", "Select all")}
              </label>
            )}
            {checked.length > 0 && (
              <div className="pw-bulk">
                <strong>
                  {t("Выбрано", "Selected")} · {checked.length}
                </strong>
                <button
                  disabled={bulkBusy}
                  className="pw-action"
                  onClick={() => setChecked(new Set())}
                >
                  {t("Снять выбор", "Clear")}
                </button>
                <div>
                  <button
                    disabled={bulkBusy}
                    className="pw-btn"
                    onClick={() => setBulkAction("allow_agents")}
                  >
                    {t("Доступ агентам", "Allow agents")}
                  </button>
                  <button
                    disabled={bulkBusy}
                    className="pw-btn"
                    onClick={() => void applyBulk("deny_agents")}
                  >
                    {t("Закрыть доступ", "Deny agents")}
                  </button>
                  <IconButton
                    disabled={bulkBusy}
                    label={t("Удалить выбранные", "Delete selected")}
                    onClick={() => setBulkAction("delete")}
                  >
                    <Trash2 size={16} />
                  </IconButton>
                </div>
              </div>
            )}
            <div
              className={"pw-list" + (checked.length ? " selecting" : "")}
              aria-label={t("Записи", "Entries")}
            >
              {filtered.map((item) => (
                <div className="pw-list-row" key={item.id}>
                  <input
                    type="checkbox"
                    checked={checkedIds.has(item.id)}
                    disabled={bulkBusy}
                    aria-label={t("Выбрать", "Select") + " " + item.title}
                    onChange={(e) => {
                      const next = new Set(checkedIds);
                      if (e.target.checked) next.add(item.id);
                      else next.delete(item.id);
                      setChecked(next);
                    }}
                  />
                  <button
                    aria-current={selected?.id === item.id ? "true" : undefined}
                    onClick={() => {
                      setSelectedId(item.id);
                      setCompactDetail(true);
                    }}
                  >
                    <Badge item={item} />
                    <span className="pw-row-text">
                      <strong>{item.title}</strong>
                      <small>
                        {item.username || categories[item.category].title}
                      </small>
                    </span>
                    {item.allowAgents && (
                      <ShieldCheck
                        className="pw-row-shield"
                        size={16}
                        aria-label={t(
                          "Доступно агентам",
                          "Agent access enabled",
                        )}
                      />
                    )}
                  </button>
                </div>
              ))}
              {!filtered.length && (
                <p className="pw-list-status">{emptyLabel}</p>
              )}
            </div>
            {bulkError && (
              <p className="pw-error" role="alert">
                {bulkError}
              </p>
            )}
          </>
        )}
      </aside>
      <section className="pw-canvas">
        {selected && load === "ready" ? (
          !covered &&
          !dialog &&
          !bulkAction && (
            <Detail
              key={selected.id}
              item={selected}
              back={() => setCompactDetail(false)}
              update={update}
              refresh={() => void refresh(true)}
              remove={(id) => {
                setItems((rows) => rows.filter((row) => row.id !== id));
                setCompactDetail(false);
                void refresh(true);
              }}
            />
          )
        ) : (
          <div className="pw-empty">
            <Fingerprint size={34} />
            <h2>
              {isDesktop
                ? t("Ваше хранилище паролей", "Your password vault")
                : t(
                    "Пароли доступны в приложении",
                    "Passwords are available in the desktop app",
                  )}
            </h2>
            <p>
              {!isDesktop
                ? t(
                    `Откройте ${APP_NAME} на компьютере, чтобы работать с локальным хранилищем.`,
                    `Open ${APP_NAME} on your computer to use your local vault.`,
                  )
                : items.length
                  ? t(
                      "Измените поиск или фильтр, чтобы найти запись.",
                      "Change the search or filter to find an entry.",
                    )
                  : t(
                      "Добавьте первую запись или перенесите пароли из другого менеджера.",
                      "Add your first entry or import passwords from another manager.",
                    )}
            </p>
          </div>
        )}
      </section>
      {bulkAction && (
        <Modal
          title={
            bulkAction === "delete"
              ? t("Удалить выбранные записи?", "Delete selected entries?")
              : t("Разрешить доступ агентам?", "Allow agent access?")
          }
          close={() => {
            if (!bulkWriting.current) setBulkAction(null);
          }}
        >
          <p>
            {bulkAction === "delete"
              ? t(
                  "Записи будут удалены без возможности восстановления.",
                  "These entries will be permanently deleted.",
                )
              : accessDescription}
          </p>
          <p>
            {t("Выбрано записей", "Selected entries")} · {checked.length}
          </p>
          <div className="pw-actions">
            <button
              className="pw-btn"
              disabled={bulkBusy}
              onClick={() => setBulkAction(null)}
            >
              {t("Отмена", "Cancel")}
            </button>
            <button
              className={
                "pw-btn " +
                (bulkAction === "delete" ? "destructive" : "primary")
              }
              disabled={bulkBusy}
              onClick={() => void applyBulk(bulkAction)}
            >
              {bulkAction === "delete"
                ? t("Удалить", "Delete")
                : t("Разрешить", "Allow")}
            </button>
          </div>
        </Modal>
      )}
      {dialog === "add" && (
        <Editor
          initial={blank}
          close={() => setDialog(null)}
          saved={(item) => {
            update(item);
            setSelectedId(item.id);
            setQuery("");
            setFilter("all");
            setCompactDetail(true);
            setDialog(null);
          }}
        />
      )}
      {dialog === "import" && (
        <ImportDialog
          close={() => setDialog(null)}
          imported={() => {
            setQuery("");
            setFilter("all");
            void refresh();
          }}
        />
      )}
    </section>
  );
}
