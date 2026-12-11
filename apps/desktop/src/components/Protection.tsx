import { useEffect, useRef, useState } from "react";
import {
  Check,
  ChevronDown,
  Cloud,
  Fingerprint,
  Github,
  Layers3,
  LockKeyhole,
  LogOut,
  KeyRound,
  Plus,
  RefreshCw,
  Server,
  ShieldCheck,
  UserRound,
} from "lucide-react";
import { APP_NAME, DEFAULT_VAULT_DIR } from "../config/brand";
import { backend, isDesktop } from "../lib/backend";
import type {
  CloudSessionStatus,
  DiscoveryReport,
  SecretMeta,
  SyncStatus,
} from "../lib/model";
import { errorMessage, Modal, Toggle } from "./shared";
import { AccountDevices } from "./AuthScreen";
import { avatarSource } from "../lib/avatar";
import { SelectDropdown } from "./SelectDropdown";
import type { SettingsProps } from "./Connections";
import "./protection.css";

type Report = (message: string) => void;

interface AccountProps {
  session: CloudSessionStatus;
  refreshSession: () => Promise<void>;
  updateSession: (value: CloudSessionStatus) => void;
}

function Account({
  reload,
  report,
  session,
  avatarUrl,
  refreshSession,
  updateSession,
}: AccountProps & {
  avatarUrl?: string | null;
  reload: () => Promise<void>;
  report: Report;
}) {
  const [action, setAction] = useState("");
  const [error, setError] = useState("");
  const lock = useRef(false);

  async function run(label: string, work: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true;
    setAction(label);
    setError("");
    try {
      await work();
    } catch (cause) {
      setError(errorMessage(cause));
      await refreshSession();
    } finally {
      lock.current = false;
      setAction("");
    }
  }

  function sync() {
    void run("sync", async () => {
      const result = await backend.cloudSyncNow();
      updateSession({
        ...session,
        sync_version: result.version,
        updated_at: result.updated_at,
      });
      await reload();
      const copy = isDesktop
        ? "Память синхронизирована"
        : "Демо-копия обновлена в этом окне";
      report(`${copy}. Версия ${result.version}.`);
    });
  }

  function logout() {
    void run("logout", async () => {
      updateSession(await backend.cloudLogout());
    });
  }

  const identity = session.display_name || session.email || "Мой аккаунт";
  const photo = avatarSource(avatarUrl);
  const hasCopy = session.sync_version > 0;
  const updatedAt = session.updated_at ? new Date(session.updated_at) : null;
  const copyDate =
    updatedAt && Number.isFinite(updatedAt.getTime())
      ? updatedAt.toLocaleString("ru", {
          day: "numeric",
          month: "short",
          hour: "2-digit",
          minute: "2-digit",
        })
      : null;
  const syncLabel =
    action === "sync"
      ? "Синхронизируем…"
      : error
        ? "Не удалось обновить аккаунт"
        : hasCopy
          ? isDesktop
            ? "Копия в облаке"
            : "Демо-копия в этом окне"
          : "Первая копия ещё не создана";
  return (
    <section
      data-tour="cloud-sync-card"
      id="cloud-account"
      tabIndex={-1}
      className="backup account-card"
      aria-labelledby="account-heading"
    >
      <div className="account-heading">
        <Cloud size={17} aria-hidden="true" />
        <h2 id="account-heading">Аккаунт {APP_NAME}</h2>
      </div>
      <div className="account-person">
        <span className="protection-avatar" aria-hidden="true">
          {session.signed_in && photo ? (
            <img src={photo} className="account-avatar-img" alt="" />
          ) : session.signed_in ? (
            Array.from(identity)[0]?.toLocaleUpperCase()
          ) : (
            <UserRound size={24} />
          )}
        </span>
        <div className="row-copy">
          <strong>{session.signed_in ? identity : "Гость"}</strong>
          {session.signed_in && session.display_name && session.email && (
            <small>{session.email}</small>
          )}
          {!session.signed_in && (
            <small>Память хранится на этом устройстве</small>
          )}
        </div>
      </div>
      {session.signed_in && (
        <>
          <p
            className="protection-sync"
            role="status"
            data-state={
              action === "sync"
                ? "pending"
                : error
                  ? "error"
                  : hasCopy
                    ? "saved"
                    : "new"
            }
          >
            <i aria-hidden="true" />
            <span>
              {syncLabel}
              {hasCopy && !action && !error && copyDate && (
                <time dateTime={session.updated_at ?? undefined}>
                  {" "}
                  · {copyDate}
                </time>
              )}
            </span>
          </p>
          <AccountDevices devices={session.devices} />
          <div className="protection-actions">
            <button className="primary" disabled={!!action} onClick={sync}>
              <RefreshCw size={15} />
              {action === "sync" ? "Синхронизация…" : "Синхронизировать сейчас"}
            </button>
            <button
              className="protection-logout"
              disabled={!!action}
              onClick={logout}
            >
              <LogOut size={14} />
              {action === "logout" ? "Выходим…" : "Выйти"}
            </button>
          </div>
        </>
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
function validSshPath(path: string) {
  const parts = path.replace(/^\/(?:~\/)?/, "").split("/");
  return (
    path.startsWith("/") &&
    parts.every(
      (part) =>
        part !== "." && part !== ".." && /^[A-Za-z0-9._@+-]+$/.test(part),
    )
  );
}
function isServerAddress(address: string) {
  try {
    const parsed = new URL(address);
    if (parsed.protocol === "ssh:") {
      const raw =
        /^ssh:\/\/(?:[a-z0-9][a-z0-9._-]*@)?(?:[a-z0-9][a-z0-9._-]*|\[[a-f0-9:.]+\])(?::([0-9]+))?(\/.*)$/i.exec(
          address,
        );
      return !!raw && (!raw[1] || Number(raw[1]) > 0) && validSshPath(raw[2]);
    }
    return (
      parsed.protocol === "https:" &&
      !parsed.username &&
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
  const remotePath = path.startsWith("~/") ? "/" + path : path;
  return /^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(alias) && validSshPath(remotePath)
    ? `ssh://${alias}${remotePath}`
    : "";
}

function GitBackup({
  hasCloudCopy,
  refreshDiscovery,
  discovery,
  reload,
  report,
}: {
  hasCloudCopy: boolean;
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
  const [createdRepo, setCreatedRepo] = useState("");
  const [retryUrl, setRetryUrl] = useState("");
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
    function didSync(event: Event) {
      active = false; // A delayed initial query must not overwrite the new status.
      setStatus((event as CustomEvent<SyncStatus>).detail);
    }
    window.addEventListener("vault-backup-synced", didSync);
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
      window.removeEventListener("vault-backup-synced", didSync);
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
      let result: SyncStatus;
      if (source === "create") {
        const created = await backend.githubCreate(repoName.trim());
        setGithubAddress(created.remote_url);
        const slug = created.remote_url
          .slice("https://github.com/".length)
          .replace(/\.git$/, "");
        setCreatedRepo(slug);
        setRepo(slug);
        if (refreshDiscovery) {
          await refreshDiscovery().catch((cause) =>
            report(errorMessage(cause)),
          );
        }
        if (!created.status) {
          setRetryUrl(created.remote_url);
          throw new Error(
            "Репозиторий создан. " +
              (created.sync_error || "Не удалось отправить копию."),
          );
        }
        result = created.status;
      } else {
        result = await backend.sync(target, source === "list");
      }
      setRetryUrl("");
      setStatus(result);
      if (area === "github") setGithubAddress(result.remote_url || target);
      else setSshAddress(result.remote_url || target);
      await reload().catch((cause) => report(errorMessage(cause)));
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
  const repos = Array.from(
    new Set([createdRepo, ...(github?.repos || [])]),
  ).filter((slug) => githubUrl(slug));
  const savedRemote = status?.remote_url || "";
  return (
    <>
      <details className="backup protection-advanced">
        <summary className="protection-summary">
          <span className="protection-icon">
            <Layers3 size={19} />
          </span>
          <span>
            <strong>Дополнительные копии</strong>
            <small>Для продвинутых · GitHub и свой сервер</small>
          </span>
          <ChevronDown size={16} />
        </summary>
        <section className="backup protection-block">
          <div className="section-line">
            <Github size={19} />
            <h2>Личный GitHub</h2>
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
          <p className="protection-description">
            Храните копию памяти в закрытом репозитории своего GitHub. Доступ к
            ней будет у вас и у тех, кого вы пригласите.
          </p>
          <p className="muted">
            {!github
              ? "Ищем GitHub на компьютере…"
              : github.authenticated
                ? `GitHub подключён${github.username ? " · @" + github.username : ""}`
                : github.gh_installed
                  ? "Чтобы выбрать закрытый репозиторий из списка, войдите через GitHub CLI. Также можно вставить адрес вручную."
                  : "Вставьте адрес закрытого репозитория. Чтобы создать новый прямо здесь, подключите GitHub CLI."}
          </p>
          {confirmed && isGithubAddress(savedRemote) && (
            <p className="protection-caption">
              {isDesktop ? "Подключено" : "Демо-копия"} ·{" "}
              <span className="selectable-text">{savedRemote}</span>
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
                    <div className="protection-repo-field">
                      <label htmlFor="github-repo">Выбрать существующий</label>
                      <SelectDropdown
                        id="github-repo"
                        label="Выбрать существующий"
                        value={repo}
                        disabled={!!action}
                        onChange={setRepo}
                        options={[
                          { value: "", label: "Выберите из списка" },
                          ...repos.map((slug) => ({
                            value: slug,
                            label: slug,
                            icon: <Github size={15} />,
                          })),
                        ]}
                      />
                    </div>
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
          {retryUrl && (
            <button
              className="pill"
              disabled={!!action}
              onClick={() => void attach("github", retryUrl, "list")}
            >
              Повторить отправку
            </button>
          )}
        </section>
        <section className="backup protection-block">
          <div className="section-line">
            <Server size={19} />
            <h2>Свой сервер · VPS / SSH</h2>
          </div>
          <p className="protection-description">
            Выберите сервер с установленным Git. Если по указанному SSH-пути ещё
            нет репозитория, {APP_NAME} создаст его при подключении.
          </p>
          <p className="muted">
            {!discovery
              ? "Ищем сохранённые серверы…"
              : discovery.ssh_hosts.length
                ? "Нашли сохранённые подключения на этом компьютере. Выберите сервер."
                : "Сохранённых подключений пока нет. Введите адрес сервера вручную."}
          </p>
          {confirmed &&
            isServerAddress(savedRemote) &&
            !isGithubAddress(savedRemote) && (
              <p className="protection-caption">
                {isDesktop ? "Подключено" : "Демо-копия"} ·{" "}
                <span className="selectable-text">{savedRemote}</span>
              </p>
            )}
          <fieldset disabled={!!action} className="fields protection-controls">
            {!!discovery?.ssh_hosts.length && (
              <div className="protection-repo-field">
                <label htmlFor="ssh-host">Сохранённый сервер</label>
                <SelectDropdown
                  id="ssh-host"
                  label="Сохранённый сервер"
                  placeholder="Выберите сервер"
                  alwaysSearchable
                  disabled={!!action}
                  value={alias}
                  onChange={setAlias}
                  options={discovery.ssh_hosts.map((host) => ({
                    value: host.alias,
                    label: host.hostname
                      ? host.alias +
                        " · " +
                        (host.user ? host.user + "@" : "") +
                        host.hostname +
                        (host.port ? ":" + host.port : "")
                      : host.alias,
                    icon: <Server size={15} />,
                  }))}
                />
              </div>
            )}
            {!!discovery?.ssh_hosts.length && (
              <form
                className="protection-inline"
                onSubmit={(event) => {
                  event.preventDefault();
                  void attach("ssh", address);
                }}
              >
                <label>
                  {alias
                    ? "Путь к репозиторию на " + alias
                    : "Путь к репозиторию"}
                  <input
                    required
                    spellCheck={false}
                    autoCapitalize="none"
                    disabled={!alias}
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
      </details>
      <div className="backup protection-restore">
        <details className="restore">
          <summary className="protection-summary">
            <span className="protection-icon">
              <ShieldCheck size={19} />
            </span>
            <span>
              <strong>Проверить восстановление при потере Mac</strong>
              <small>Как вернуть память на новом компьютере</small>
            </span>
            <ChevronDown size={15} />
          </summary>
          <ol>
            <li>
              <strong>Проверьте копию</strong>
              <small>
                {!isDesktop
                  ? "В деморежиме копия хранится только в этом окне."
                  : hasCloudCopy
                    ? "У вашего аккаунта есть облачная копия."
                    : confirmed
                      ? "Дополнительное хранилище подтвердило синхронизацию."
                      : "Перед переносом нажмите «Синхронизировать сейчас», чтобы создать облачную копию."}
              </small>
            </li>
            <li>
              <strong>На новом компьютере</strong>
              <small>
                {confirmed && !hasCloudCopy
                  ? `Скачайте копию из репозитория в домашнюю папку под именем ${DEFAULT_VAULT_DIR}.`
                  : `Для восстановления из облака откройте ${APP_NAME}, войдите в тот же аккаунт и нажмите «Синхронизировать сейчас».`}
              </small>
            </li>
            <li>
              <strong>Проверьте содержимое</strong>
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
  account,
}: SettingsProps & {
  account: AccountProps;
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
      <Account
        {...account}
        avatarUrl={settings.avatar_data_url}
        reload={reload}
        report={report}
      />
      <section className="backup protection-private">
        <div className="protection-section-title">
          <span className="protection-icon">
            <LockKeyhole size={19} />
          </span>
          <h2>Приватность и пароли</h2>
        </div>
        <div className="setting-row protection-biometric">
          <span className="glyph">
            <Fingerprint />
          </span>
          <div className="row-copy">
            <strong>Touch ID</strong>
            <small>Подтверждать сохранение ключей отпечатком пальца</small>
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
        <div className="protection-keys-heading">
          <h3>Сохранённые ключи</h3>
          <button className="pill" onClick={() => setModal(true)}>
            <Plus size={14} />
            Добавить ключ
          </button>
        </div>
        <p className="protection-key-privacy">
          {APP_NAME} шифрует ключи на этом устройстве. Доступ агентов к
          отдельным учётным записям можно включить в разделе «Пароли».
        </p>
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
          <div className="protection-empty">Пока нет сохранённых ключей.</div>
        )}
      </section>
      <GitBackup
        hasCloudCopy={
          account.session.signed_in && account.session.sync_version > 0
        }
        discovery={discovery}
        reload={reload}
        report={report}
        refreshDiscovery={refreshDiscovery}
      />
      {modal && (
        <Modal title="Добавить ключ" close={close}>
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
            <p>
              {isDesktop
                ? "Ключ хранится в зашифрованном виде на этом устройстве."
                : "В деморежиме сохраняются только название и описание. Используйте пример ключа."}
            </p>
            <label>
              Название
              <input
                autoFocus
                value={name}
                onChange={(e) => setName(e.target.value)}
              />
            </label>
            <label>
              Ключ или пароль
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
              Сохранить ключ
            </button>
          </form>
        </Modal>
      )}
    </div>
  );
}
