import {
  useEffect,
  useId,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
} from "react";
import {
  Check,
  ChevronDown,
  Cloud,
  Fingerprint,
  Github,
  HardDrive,
  KeyRound,
  Laptop,
  Plus,
  RefreshCw,
  Server,
  ShieldCheck,
  Smartphone,
} from "lucide-react";
import {
  APP_NAME,
  DEFAULT_CLOUD_SERVER,
  DEFAULT_VAULT_DIR,
} from "../config/brand";
import { backend, isDesktop } from "../lib/backend";
import type {
  CloudSessionStatus,
  DiscoveryReport,
  SecretMeta,
  SyncStatus,
} from "../lib/model";
import { errorMessage, Modal, Toggle } from "./shared";
import type { SettingsProps } from "./Connections";
import "./protection.css";

type Report = (message: string) => void;

function Account({
  reload,
  report,
}: {
  reload: () => Promise<void>;
  report: Report;
}) {
  const [session, setSession] = useState<CloudSessionStatus | null>(null);
  const [statusAttempt, setStatusAttempt] = useState(0);
  const [statusError, setStatusError] = useState("");
  const [server, setServer] = useState(DEFAULT_CLOUD_SERVER);
  const [register, setRegister] = useState(false);
  const tabId = useId();
  const tabs = useRef<HTMLDivElement>(null);
  function selectMode(next: boolean) {
    if (next === register) return;
    setRegister(next);
    setPassword("");
    setError("");
  }
  function navigateTabs(event: KeyboardEvent<HTMLDivElement>) {
    let next = register;
    switch (event.key) {
      case "ArrowLeft":
      case "ArrowRight":
        next = !register;
        break;
      case "Home":
        next = false;
        break;
      case "End":
        next = true;
        break;
      default:
        return;
    }
    event.preventDefault();
    selectMode(next);
    tabs.current
      ?.querySelectorAll<HTMLButtonElement>('[role="tab"]')
      [Number(next)]?.focus();
  }
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [name, setName] = useState("");
  const [action, setAction] = useState("");
  const [error, setError] = useState("");
  const lock = useRef(false);

  useEffect(() => {
    let active = true;
    setStatusError("");
    backend
      .cloudStatus()
      .then((result) => {
        if (active) {
          setSession(result);
          setServer(result.server_url || DEFAULT_CLOUD_SERVER);
        }
      })
      .catch((cause) => {
        if (active) setStatusError(errorMessage(cause));
      });
    return () => {
      active = false;
    };
  }, [statusAttempt]);

  async function run(label: string, work: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true;
    setAction(label);
    setError("");
    try {
      await work();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      lock.current = false;
      setAction("");
    }
  }

  function authenticate(event: FormEvent) {
    event.preventDefault();
    void run("auth", async () => {
      const address = server.trim() || DEFAULT_CLOUD_SERVER;
      const result = register
        ? await backend.cloudRegister(
            address,
            email.trim(),
            password,
            name.trim() || null,
          )
        : await backend.cloudLogin(address, email.trim(), password);
      setPassword("");
      setSession(result);
      setServer(result.server_url || address);
    });
  }

  function sync() {
    void run("sync", async () => {
      const result = await backend.cloudSyncNow();
      setSession(
        (current) =>
          current && {
            ...current,
            sync_version: result.version,
            updated_at: result.updated_at,
          },
      );
      await reload();
      const copy = isDesktop
        ? "Память синхронизирована"
        : "Демо-копия обновлена в этом окне";
      report(`${copy}. Версия ${result.version}.`);
    });
  }

  function logout() {
    void run("logout", async () => {
      const result = await backend.cloudLogout();
      setPassword("");
      setName("");
      setRegister(false);
      setSession(result);
      setStatusError("");
      setServer(result.server_url || DEFAULT_CLOUD_SERVER);
    });
  }

  const identity = session?.display_name || session?.email || APP_NAME;
  return (
    <section className="backup account-card">
      <div className="account-heading">
        <span className="account-emblem">
          <Cloud size={23} />
        </span>
        <div>
          <h2>Аккаунт {APP_NAME}</h2>
          <p>Mac · Windows · iPhone</p>
        </div>
      </div>
      {!session ? (
        statusError ? (
          <div>
            <p className="protection-error" role="alert">
              {statusError}
            </p>
            <div className="protection-actions">
              <button
                disabled={!!action}
                className="pill"
                onClick={() => setStatusAttempt((n) => n + 1)}
              >
                Проверить ещё раз
              </button>
              <button
                className="text-button"
                disabled={!!action}
                onClick={logout}
              >
                Выйти на этом устройстве
              </button>
            </div>
          </div>
        ) : (
          <p role="status" className="muted">
            Проверяем аккаунт…
          </p>
        )
      ) : session.signed_in ? (
        <>
          <div className="account-person">
            <span className="protection-avatar" aria-hidden="true">
              {Array.from(identity)[0]?.toLocaleUpperCase()}
            </span>
            <div className="row-copy">
              <strong>{identity}</strong>
              {session.display_name && session.email && (
                <small>{session.email}</small>
              )}
            </div>
          </div>
          <ul className="protection-devices" aria-label="Устройства аккаунта">
            {session.devices.map((device, index) => (
              <li key={device.created_at + device.device_name + index}>
                {/ios|iphone|android/i.test(device.platform) ? (
                  <Smartphone size={15} />
                ) : (
                  <Laptop size={15} />
                )}
                <span>{device.device_name || device.platform}</span>
                {device.is_current && <small>Это устройство</small>}
              </li>
            ))}
          </ul>
          <p className="protection-caption">
            Версия памяти · {session.sync_version}
            {session.updated_at &&
              Number.isFinite(Date.parse(session.updated_at)) &&
              ` · ${new Date(session.updated_at).toLocaleString("ru", { dateStyle: "short", timeStyle: "short" })}`}
          </p>
          <div className="protection-actions">
            <button className="primary" disabled={!!action} onClick={sync}>
              <RefreshCw size={15} />
              {action === "sync" ? "Синхронизация…" : "Синхронизировать сейчас"}
            </button>
            <button className="pill" disabled={!!action} onClick={logout}>
              {action === "logout" ? "Выходим…" : "Выйти"}
            </button>
          </div>
        </>
      ) : (
        <form className="fields protection-form" onSubmit={authenticate}>
          <p className="muted">
            Войдите, чтобы синхронизировать память между устройствами.
          </p>
          <div
            ref={tabs}
            className="protection-tabs"
            role="tablist"
            aria-label="Аккаунт"
            onKeyDown={navigateTabs}
          >
            {["Вход", "Регистрация"].map((mode, index) => (
              <button
                key={mode}
                type="button"
                role="tab"
                id={tabId + "-tab-" + index}
                aria-selected={Number(register) === index}
                aria-controls={tabId + "-panel"}
                tabIndex={Number(register) === index ? 0 : -1}
                disabled={!!action}
                onClick={() => selectMode(index === 1)}
              >
                {mode}
              </button>
            ))}
          </div>
          <fieldset
            disabled={!!action}
            role="tabpanel"
            id={tabId + "-panel"}
            aria-labelledby={tabId + "-tab-" + Number(register)}
          >
            <div className="account-inputs">
              <label>
                Почта
                <input
                  type="email"
                  autoComplete="email"
                  placeholder="name@example.com"
                  required
                  value={email}
                  onChange={(e) => setEmail(e.target.value)}
                />
              </label>
              <label>
                Пароль
                <input
                  type="password"
                  autoComplete={register ? "new-password" : "current-password"}
                  placeholder={register ? "От 8 символов" : undefined}
                  minLength={register ? 8 : undefined}
                  required
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                />
              </label>
              {register && (
                <label>
                  Имя (по желанию)
                  <input
                    autoComplete="nickname"
                    value={name}
                    onChange={(e) => setName(e.target.value)}
                  />
                </label>
              )}
            </div>
            <details className="protection-disclosure">
              <summary>
                Изменить адрес сервера <ChevronDown size={13} />
              </summary>
              <label>
                Адрес сервера
                <input
                  type="url"
                  placeholder={DEFAULT_CLOUD_SERVER}
                  value={server}
                  autoCapitalize="none"
                  spellCheck={false}
                  onChange={(e) => setServer(e.target.value)}
                />
              </label>
            </details>
            <div className="protection-actions">
              <button className="primary" disabled={!email.trim() || !password}>
                {action === "auth"
                  ? "Подождите…"
                  : register
                    ? "Создать аккаунт"
                    : "Войти"}
              </button>
            </div>
          </fieldset>
        </form>
      )}
      {error && (
        <p role="alert" className="protection-error">
          {error}
        </p>
      )}
    </section>
  );
}

const repoComponent = /^(?!-|\.{1,2}$)[A-Za-z0-9._-]+$/;
function githubUrl(repo: string) {
  const parts = repo.split("/");
  return parts.length === 2 && parts.every((part) => repoComponent.test(part))
    ? `https://github.com/${repo}.git`
    : "";
}
function isGithubAddress(address: string) {
  return /^(?:https:\/\/github\.com\/|ssh:\/\/(?:git@)?github\.com\/|git@github\.com:)[\w.-]+\/[\w.-]+$/i.test(
    address,
  );
}
function isServerAddress(address: string) {
  try {
    const parsed = new URL(address);
    return (
      (parsed.protocol === "ssh:" ||
        (parsed.protocol === "https:" && !parsed.username)) &&
      !!parsed.hostname &&
      !parsed.password &&
      parsed.pathname.length > 1 &&
      !parsed.search &&
      !parsed.hash &&
      !/[\s\u0000-\u001f]/.test(address)
    );
  } catch {
    return false;
  }
}
function hostAddress(alias: string, path: string) {
  if (
    !/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(alias) ||
    !/^(?:~?\/)[A-Za-z0-9._/@+-]+$/.test(path)
  )
    return "";
  return `ssh://${alias}${path.startsWith("/") ? path : "/" + path}`;
}

function GitBackup({
  refreshDiscovery,
  discovery,
  reload,
  report,
}: {
  refreshDiscovery?: () => Promise<void>;
  discovery: DiscoveryReport | null;
  reload: () => Promise<void>;
  report: Report;
}) {
  const [status, setStatus] = useState<SyncStatus | null>(null);
  const [githubAddress, setGithubAddress] = useState("");
  const [sshAddress, setSshAddress] = useState("");
  const [repoName, setRepoName] = useState(APP_NAME.toLowerCase() + "-vault");
  const [repo, setRepo] = useState("");
  const [alias, setAlias] = useState("");
  const [path, setPath] = useState(`~/${APP_NAME.toLowerCase()}-vault.git`);
  const [action, setAction] = useState("");
  const lock = useRef(false);
  const [feedback, setFeedback] = useState({
    area: "",
    error: "",
    message: "",
  });
  const github = discovery?.github;
  const confirmed = status?.is_git_repo && status.remote_url && status.synced;

  useEffect(() => {
    let active = true;
    backend
      .status()
      .then((result) => {
        if (!active) return;
        setStatus(result);
        const remote = result.remote_url || "";
        if (isGithubAddress(remote)) setGithubAddress(remote);
        else if (isServerAddress(remote)) setSshAddress(remote);
      })
      .catch((cause) => {
        if (active) report(errorMessage(cause));
      });
    return () => {
      active = false;
    };
  }, [report]);

  async function attach(
    area: "github" | "ssh",
    address: string,
    source: "create" | "list" | "manual" = "manual",
  ) {
    if (lock.current) return;
    lock.current = true;
    setAction(area);
    setFeedback({ area, error: "", message: "" });
    try {
      const target = address.trim();
      if (
        source !== "create" &&
        !(area === "github" ? isGithubAddress(target) : isServerAddress(target))
      ) {
        throw new Error("Проверьте адрес репозитория.");
      }
      const result =
        source === "create"
          ? await backend.githubCreate(repoName.trim())
          : await backend.sync(target, source === "list");
      setStatus(result);
      if (area === "github") setGithubAddress(result.remote_url || target);
      else setSshAddress(result.remote_url || target);
      await reload();
      setFeedback({
        area,
        error: "",
        message: isDesktop
          ? "Копия синхронизирована."
          : "Демо-копия обновлена в этом окне.",
      });
    } catch (cause) {
      setStatus(null);
      setFeedback({
        area,
        error: errorMessage(cause),
        message: "",
      });
    } finally {
      lock.current = false;
      setAction("");
    }
  }

  function notice(area: string) {
    if (feedback.area !== area) return null;
    return feedback.error ? (
      <p className="protection-error" role="alert">
        {feedback.error}
      </p>
    ) : (
      <p className="connected" role="status">
        {feedback.message}
      </p>
    );
  }

  async function refresh() {
    if (!refreshDiscovery || lock.current) return;
    lock.current = true;
    setAction("refresh");
    setFeedback({ area: "", message: "", error: "" });
    try {
      await refreshDiscovery();
    } catch (cause) {
      setFeedback({ area: "github", message: "", error: errorMessage(cause) });
    } finally {
      lock.current = false;
      setAction("");
    }
  }

  const address = hostAddress(alias, path.trim());
  const repos = github?.repos.filter((slug) => githubUrl(slug)) || [];
  const savedRemote = status?.remote_url || "";
  return (
    <>
      <section className="backup protection-block">
        <div className="section-line">
          <Github size={19} />
          <h2>
            Личный GitHub <span>(по желанию)</span>
          </h2>
          {refreshDiscovery && (
            <button
              className="pill protection-refresh"
              disabled={!!action}
              onClick={refresh}
              aria-label="Обновить список GitHub и серверов"
            >
              <RefreshCw size={13} />
              <span>{action === "refresh" ? "Проверяем…" : "Обновить"}</span>
            </button>
          )}
        </div>
        <p className="muted">
          {!github
            ? "Ищем GitHub на компьютере…"
            : github.authenticated
              ? `GitHub подключён${github.username ? " · @" + github.username : ""}`
              : github.gh_installed
                ? "Для создания копии войдите в GitHub CLI или укажите адрес вручную."
                : "Укажите адрес своего приватного репозитория. С GitHub CLI его можно создать здесь."}
        </p>
        {confirmed && isGithubAddress(savedRemote) && (
          <p className="protection-caption">
            {isDesktop ? "Подключено" : "Демо-копия"} · {savedRemote}
          </p>
        )}
        <fieldset disabled={!!action} className="fields protection-controls">
          {github?.authenticated && (
            <>
              <form
                className="protection-inline"
                onSubmit={(event) => {
                  event.preventDefault();
                  void attach("github", "", "create");
                }}
              >
                <label>
                  Новый приватный репозиторий
                  <input
                    required
                    value={repoName}
                    spellCheck={false}
                    autoCapitalize="none"
                    onChange={(e) => setRepoName(e.target.value)}
                  />
                </label>
                <button
                  className="pill"
                  disabled={!repoComponent.test(repoName.trim())}
                >
                  Создать приватный репозиторий
                </button>
              </form>
              {repos.length > 0 && (
                <form
                  className="protection-inline"
                  onSubmit={(event) => {
                    event.preventDefault();
                    void attach("github", githubUrl(repo), "list");
                  }}
                >
                  <label>
                    Выбрать существующий
                    <select
                      value={repo}
                      onChange={(e) => setRepo(e.target.value)}
                    >
                      <option value="">Выберите из списка</option>
                      {repos.map((slug) => (
                        <option key={slug} value={slug}>
                          {slug}
                        </option>
                      ))}
                    </select>
                  </label>
                  <button className="pill" disabled={!repos.includes(repo)}>
                    Подключить
                  </button>
                </form>
              )}
            </>
          )}
          <details
            className="protection-disclosure"
            open={!github?.authenticated || !!githubAddress || undefined}
          >
            <summary>
              Указать адрес GitHub вручную <ChevronDown size={13} />
            </summary>
            <form
              className="protection-inline"
              onSubmit={(event) => {
                event.preventDefault();
                void attach("github", githubAddress);
              }}
            >
              <label>
                Адрес приватного репозитория
                <input
                  required
                  spellCheck={false}
                  autoCapitalize="none"
                  placeholder="https://github.com/имя/память.git"
                  value={githubAddress}
                  onChange={(e) => setGithubAddress(e.target.value)}
                />
              </label>
              <button
                className="pill"
                disabled={!isGithubAddress(githubAddress.trim())}
              >
                Синхронизировать
              </button>
            </form>
          </details>
        </fieldset>
        {action === "github" && <p role="status">Подключаем репозиторий…</p>}
        {notice("github")}
      </section>
      <section className="backup protection-block">
        <div className="section-line">
          <Server size={19} />
          <h2>Свой сервер (SSH)</h2>
        </div>
        <p className="muted">
          {!discovery
            ? "Ищем сохранённые серверы…"
            : discovery.ssh_hosts.length
              ? "Выберите сервер и укажите путь к готовому Git-репозиторию."
              : "Сохранённых серверов пока нет. Подключите Git-репозиторий по SSH-адресу."}
        </p>
        {confirmed &&
          isServerAddress(savedRemote) &&
          !isGithubAddress(savedRemote) && (
            <p className="protection-caption">
              {isDesktop ? "Подключено" : "Демо-копия"} · {savedRemote}
            </p>
          )}
        <fieldset disabled={!!action} className="fields protection-controls">
          {!!discovery?.ssh_hosts.length && (
            <div className="host-list">
              {discovery.ssh_hosts.map((host) => (
                <button
                  key={host.alias}
                  className="host-choice"
                  type="button"
                  aria-pressed={alias === host.alias}
                  onClick={() => setAlias(host.alias)}
                >
                  <Server size={15} />
                  <span>
                    <strong>{host.alias}</strong>
                    {host.hostname && (
                      <small>
                        {host.user ? host.user + "@" : ""}
                        {host.hostname}
                        {host.port ? ":" + host.port : ""}
                      </small>
                    )}
                  </span>
                  {alias === host.alias && <Check size={14} />}
                </button>
              ))}
            </div>
          )}
          {alias && (
            <form
              className="protection-inline"
              onSubmit={(event) => {
                event.preventDefault();
                void attach("ssh", address);
              }}
            >
              <label>
                Путь к репозиторию на {alias}
                <input
                  required
                  spellCheck={false}
                  autoCapitalize="none"
                  value={path}
                  onChange={(e) => setPath(e.target.value)}
                />
              </label>
              <button className="pill" disabled={!address}>
                Подключить и синхронизировать
              </button>
            </form>
          )}
          {alias && !address && (
            <small className="muted">
              Укажите путь от / или ~/ либо введите полный SSH-адрес вручную.
            </small>
          )}
          <details
            className="protection-disclosure"
            open={!discovery?.ssh_hosts.length || !!sshAddress || undefined}
          >
            <summary>
              Указать адрес сервера вручную <ChevronDown size={13} />
            </summary>
            <form
              className="protection-inline"
              onSubmit={(event) => {
                event.preventDefault();
                void attach("ssh", sshAddress);
              }}
            >
              <label>
                Адрес репозитория (SSH или HTTPS)
                <input
                  required
                  placeholder="ssh://git@server/путь/память.git"
                  value={sshAddress}
                  autoCapitalize="none"
                  spellCheck={false}
                  onChange={(e) => setSshAddress(e.target.value)}
                />
              </label>
              <button
                className="pill"
                disabled={!isServerAddress(sshAddress.trim())}
              >
                Синхронизировать
              </button>
            </form>
          </details>
        </fieldset>
        {action === "ssh" && <p role="status">Подключаем сервер…</p>}
        {notice("ssh")}
      </section>
      <div className="backup protection-restore">
        <details className="restore">
          <summary>
            <ShieldCheck size={17} />
            Проверить: если сломается MacBook?
            <ChevronDown size={15} />
          </summary>
          <ol>
            <li>
              <strong>Проверьте копию</strong>
              <small>
                {confirmed
                  ? isDesktop
                    ? "Хранилище подтвердило синхронизацию."
                    : "В этом демо копия существует только в памяти окна."
                  : "Сначала синхронизируйте память с приватным хранилищем."}
              </small>
            </li>
            <li>
              <strong>На новом Mac</strong>
              <small>
                Скачайте из репозитория копию папки памяти и положите её в
                домашнюю папку под именем {DEFAULT_VAULT_DIR}.
              </small>
            </li>
            <li>
              <strong>Откройте приложение</strong>
              <small>
                Проверьте последнюю запись и список задач. Для зашифрованных
                секретов понадобится отдельно сохранённый ключ.
              </small>
            </li>
          </ol>
        </details>
      </div>
    </>
  );
}

export function Protection({
  settings,
  save,
  busy,
  report,
  discovery,
  reload,
  refreshDiscovery,
}: SettingsProps & {
  report: Report;
  refreshDiscovery?: () => Promise<void>;
  discovery: DiscoveryReport | null;
  reload: () => Promise<void>;
}) {
  const [secrets, setSecrets] = useState<SecretMeta[]>([]);
  const [pending, setPending] = useState(false);
  const secretLock = useRef(false);
  const [modal, setModal] = useState(false),
    [name, setName] = useState(""),
    [value, setValue] = useState(""),
    [note, setNote] = useState("");
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    backend
      .listSecrets()
      .then((result) => {
        if (active) setSecrets(result);
      })
      .catch((cause) => {
        if (active) report(errorMessage(cause));
      });
    return () => {
      active = false;
    };
  }, [report]);
  const close = () => {
    setModal(false);
    setValue("");
    setName("");
    setNote("");
    setError("");
  };
  return (
    <div className="page protection-page">
      <h1>Защита</h1>
      <Account reload={reload} report={report} />
      <GitBackup
        discovery={discovery}
        reload={reload}
        report={report}
        refreshDiscovery={refreshDiscovery}
      />
      <section>
        <div className="section-line">
          <h2>Секреты</h2>
          <button className="pill" onClick={() => setModal(true)}>
            <Plus size={13} />
            Добавить
          </button>
        </div>
        <div className="setting-row">
          <span className="glyph">
            <Fingerprint />
          </span>
          <div className="row-copy">
            <strong>Подтверждать через Touch ID</strong>
            <small>Для записи секретов на этом Mac</small>
          </div>
          <Toggle
            label="Touch ID"
            checked={settings.touch_id_secrets}
            disabled={busy}
            onChange={() =>
              save({
                ...settings,
                touch_id_secrets: !settings.touch_id_secrets,
              })
            }
          />
        </div>
        {secrets.length ? (
          secrets.map((s) => (
            <div key={s.name} className="setting-row underline">
              <KeyRound size={17} />
              <div className="row-copy">
                <strong>{s.name}</strong>
                <small>{s.note}</small>
              </div>
              <span className="masked">••••••</span>
            </div>
          ))
        ) : (
          <div className="empty">
            <HardDrive size={15} /> Сохранённых секретов пока нет
          </div>
        )}
      </section>
      {modal && (
        <Modal title="Добавить секрет" close={close}>
          <form
            className="fields"
            onSubmit={async (e) => {
              e.preventDefault();
              if (secretLock.current) return;
              secretLock.current = true;
              setPending(true);
              setError("");
              try {
                await backend.setSecret(name.trim(), value, note.trim());
                setValue("");
                setSecrets(await backend.listSecrets());
                close();
              } catch (e) {
                setError(errorMessage(e));
              } finally {
                secretLock.current = false;
                setPending(false);
              }
            }}
          >
            <label>
              Название
              <input
                autoFocus
                value={name}
                onChange={(e) => setName(e.target.value)}
              />
            </label>
            <label>
              Значение
              <input
                type="password"
                autoComplete="new-password"
                value={value}
                onChange={(e) => setValue(e.target.value)}
              />
            </label>
            <label>
              Описание
              <input value={note} onChange={(e) => setNote(e.target.value)} />
            </label>
            {error && <p role="alert">{error}</p>}
            <button
              className="primary"
              disabled={pending || !name.trim() || !value}
            >
              <Check size={15} />
              Сохранить секрет
            </button>
          </form>
        </Modal>
      )}
    </div>
  );
}
