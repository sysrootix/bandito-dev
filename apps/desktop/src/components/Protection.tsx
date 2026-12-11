import { useEffect, useRef, useState } from "react";
import {
  Check,
  ChevronDown,
  Cloud,
  Fingerprint,
  Github,
  Layers3,
  LockKeyhole,
  KeyRound,
  Plus,
  RefreshCw,
  Server,
  ShieldCheck,
} from "lucide-react";
import { APP_NAME } from "../config/brand";
import { backend, isDesktop } from "../lib/backend";
import type {
  CloudSessionStatus,
  DiscoveryReport,
  SecretMeta,
  SyncStatus,
} from "../lib/model";
import { errorMessage, Modal, Toggle } from "./shared";
import { SelectDropdown } from "./SelectDropdown";
import type { SettingsProps } from "./Connections";
import "./protection.css";

type Report = (message: string) => void;

interface AccountProps {
  session: CloudSessionStatus;
  busy: boolean;
  sync: () => Promise<void>;
}

function CloudBackup({ busy, session, sync }: AccountProps) {
  const [error, setError] = useState("");
  const [resolving, setResolving] = useState<"" | "push" | "pull">("");
  const isConflict = error.includes("Копии памяти различаются");
  async function syncNow() {
    setError("");
    try {
      await sync();
    } catch (cause) {
      setError(errorMessage(cause));
    }
  }
  async function resolveConflict(direction: "push" | "pull") {
    setResolving(direction);
    setError("");
    try {
      await backend.cloudSyncResolve(direction);
      await sync();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setResolving("");
    }
  }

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
  const syncLabel = busy
    ? "Синхронизируем…"
    : error
      ? "Не удалось обновить копию"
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
        <h2 id="account-heading">{APP_NAME} Cloud</h2>
      </div>
      {session.signed_in && (
        <>
          <p
            className="protection-sync"
            role="status"
            data-state={
              busy ? "pending" : error ? "error" : hasCopy ? "saved" : "new"
            }
          >
            <i aria-hidden="true" />
            <span>
              {syncLabel}
              {hasCopy && !busy && !error && copyDate && (
                <time dateTime={session.updated_at ?? undefined}>
                  {" "}
                  · {copyDate}
                </time>
              )}
            </span>
          </p>
          <div className="protection-actions">
            <button className="primary" disabled={busy} onClick={syncNow}>
              <RefreshCw size={15} />
              {busy ? "Синхронизация…" : "Синхронизировать сейчас"}
            </button>
          </div>
        </>
      )}
      {error && (
        <>
          <p role="alert" className="protection-error">
            {error}
          </p>
          {isConflict && (
            <div className="protection-actions">
              <button
                className="primary"
                disabled={busy || !!resolving}
                onClick={() => void resolveConflict("push")}
              >
                {resolving === "push"
                  ? "Отправляем…"
                  : "Отправить копию с этого Mac"}
              </button>
              <button
                disabled={busy || !!resolving}
                onClick={() => void resolveConflict("pull")}
              >
                {resolving === "pull"
                  ? "Загружаем…"
                  : "Загрузить из облака"}
              </button>
            </div>
          )}
        </>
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

function formatBackupDisplay(
  target: "github" | "vps",
  remoteUrl: string,
): { title: string; subtitle: string } {
  const trimmed = remoteUrl.trim();
  if (target === "github") {
    const match =
      /(?:github\.com[:/])([\w.-]+\/[\w.-]+?)(?:\.git)?$/i.exec(trimmed);
    if (match?.[1]) {
      return { title: match[1], subtitle: trimmed };
    }
    return { title: trimmed, subtitle: "" };
  }
  try {
    const parsed = new URL(trimmed);
    if (parsed.hostname) {
      return { title: parsed.hostname, subtitle: trimmed };
    }
  } catch {
    // Fallback to raw address below.
  }
  return { title: trimmed, subtitle: "" };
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
  const [editingGithub, setEditingGithub] = useState(false);
  const [editingVps, setEditingVps] = useState(false);
  const lock = useRef(false);
  const [feedback, setFeedback] = useState({
    area: "",
    error: "",
    message: "",
  });
  const github = discovery?.github;
  const confirmed = status?.github?.synced || status?.vps?.synced;
  const [privateNotes, setPrivateNotes] = useState<{ id: string; label: string }[]>([]);
  const [selection, setSelection] = useState<string[]>([]);
  const [selectionLoaded, setSelectionLoaded] = useState(false);
  async function loadSelection() {
    try {
      const [snapshot, ids] = await Promise.all([backend.snapshot(), backend.backupNoteSelection()]);
      setPrivateNotes(snapshot.topics.filter(t => t.private_by_default)
        .flatMap(t => t.notes.map(n => ({ id: t.id + "/" + n.id, label: t.title + " / " + n.title }))));
      setSelection(ids);
      setSelectionLoaded(true);
    } catch (cause) { report(errorMessage(cause)); }
  }
  async function disconnect(target: "github" | "vps") {
    if (lock.current) return;
    lock.current = true;
    setAction("disconnect");
    try {
      setStatus(await backend.disconnectBackup(target));
      if (target === "github") {
        setGithubAddress("");
        setRetryUrl("");
        setEditingGithub(false);
      } else {
        setSshAddress("");
        setEditingVps(false);
      }
      setFeedback({ area: target === "github" ? "github" : "ssh", message: "Копия отключена.", error: "" });
    } catch (cause) { report(errorMessage(cause)); }
    finally { lock.current = false; setAction(""); }
  }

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
        setGithubAddress(result.github?.remote_url || "");
        setSshAddress(result.vps?.remote_url || "");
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
        result = await backend.sync(target, source === "list", area === "github" ? "github" : "vps");
      }
      setRetryUrl("");
      setStatus(result);
      if (area === "github") {
        setGithubAddress(result.github?.remote_url || target);
        setEditingGithub(false);
      } else {
        setSshAddress(result.vps?.remote_url || target);
        setEditingVps(false);
      }
      await reload().catch((cause) => report(errorMessage(cause)));
      setFeedback({
        area,
        error: "",
        message: isDesktop
          ? "Копия синхронизирована."
          : "Демо-копия обновлена в этом окне.",
      });
    } catch (cause) {
      await backend.status().then(setStatus).catch(() => {});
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
  const githubConnected = !!status?.github;
  const vpsConnected = !!status?.vps;

  function renderConnectedCard(target: "github" | "vps") {
    const backup = status?.[target];
    if (!backup) return null;
    const display = formatBackupDisplay(target, backup.remote_url);
    const area = target === "github" ? "github" : "ssh";
    const isEditing = target === "github" ? editingGithub : editingVps;
    const toggleEdit = () => {
      if (target === "github") setEditingGithub((value) => !value);
      else setEditingVps((value) => !value);
    };
    const isSyncing = action === area;

    return (
      <div
        className="protection-connected-card"
        data-synced={backup.synced ? "true" : "false"}
      >
        <div className="protection-connected-head">
          <span
            className={
              "protection-connected-dot" + (backup.synced ? " synced" : "")
            }
            aria-hidden="true"
          />
          <div className="protection-connected-info">
            <strong className="protection-connected-name selectable-text">
              {display.title}
            </strong>
            <span className="protection-connected-state">
              {!isDesktop && "Демо-копия · "}
              {backup.synced ? "Копия актуальна" : "Ожидает синхронизации"}
            </span>
          </div>
        </div>
        {display.subtitle && (
          <code className="protection-connected-url selectable-text">
            {display.subtitle}
          </code>
        )}
        <div className="protection-connected-actions">
          <button
            type="button"
            className="primary"
            disabled={!!action}
            onClick={() => void attach(area, backup.remote_url)}
          >
            <RefreshCw
              size={14}
              className={isSyncing ? "protection-spin" : ""}
            />
            {isSyncing ? "Синхронизация…" : "Синхронизировать"}
          </button>
          <button
            type="button"
            className="pill"
            disabled={!!action}
            aria-expanded={isEditing}
            onClick={toggleEdit}
          >
            {isEditing ? "Скрыть настройки" : "Изменить"}
          </button>
          <button
            type="button"
            className="protection-disconnect"
            disabled={!!action}
            onClick={() => void disconnect(target)}
          >
            Отключить
          </button>
        </div>
      </div>
    );
  }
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
        <div className="protection-selection-block">
          <details
            className="protection-disclosure"
            onToggle={(event) => {
              if (event.currentTarget.open) void loadSelection();
            }}
          >
            <summary>
              Какие заметки копировать <ChevronDown size={13} />
            </summary>
            <div className="protection-selection-body">
              <p className="protection-caption">
                Общие заметки входят в обе копии. Приватные можно выбрать по
                одной.
              </p>
              {selectionLoaded && privateNotes.length === 0 && (
                <p className="protection-empty">Приватных заметок пока нет.</p>
              )}
              {privateNotes.length > 0 && (
                <div className="protection-note-list">
                  {privateNotes.map((note) => (
                    <label key={note.id} className="protection-note-item">
                      <input
                        type="checkbox"
                        disabled={!!action}
                        checked={selection.includes(note.id)}
                        onChange={async (event) => {
                          const next = event.target.checked
                            ? [...selection, note.id]
                            : selection.filter((id) => id !== note.id);
                          setAction("selection");
                          try {
                            setSelection(
                              await backend.backupNoteSelection(next),
                            );
                            setStatus(await backend.status());
                          } catch (cause) {
                            report(errorMessage(cause));
                          } finally {
                            setAction("");
                          }
                        }}
                      />
                      <span>{note.label}</span>
                    </label>
                  ))}
                </div>
              )}
            </div>
          </details>
        </div>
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
          {!githubConnected && (
            <p className="muted">
              {!github
                ? "Ищем GitHub на компьютере…"
                : github.authenticated
                  ? `GitHub подключён${github.username ? " · @" + github.username : ""}`
                  : github.gh_installed
                    ? "Чтобы выбрать закрытый репозиторий из списка, войдите через GitHub CLI. Также можно вставить адрес вручную."
                    : "Вставьте адрес закрытого репозитория. Чтобы создать новый прямо здесь, подключите GitHub CLI."}
            </p>
          )}
          {renderConnectedCard("github")}
          {(!githubConnected || editingGithub) && (
            <fieldset disabled={!!action} className="fields protection-controls">
              {githubConnected && (
                <p className="muted protection-edit-hint">
                  {github?.authenticated
                    ? `GitHub подключён${github.username ? " · @" + github.username : ""}. Выберите другой репозиторий или укажите адрес вручную.`
                    : "Укажите новый адрес закрытого репозитория."}
                </p>
              )}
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
                open={!github?.authenticated || undefined}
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
          )}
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
          {!vpsConnected && (
            <p className="muted">
              {!discovery
                ? "Ищем сохранённые серверы…"
                : discovery.ssh_hosts.length
                  ? "Нашли сохранённые подключения на этом компьютере. Выберите сервер."
                  : "Сохранённых подключений пока нет. Введите адрес сервера вручную."}
            </p>
          )}
          {renderConnectedCard("vps")}
          {(!vpsConnected || editingVps) && (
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
                open={!discovery?.ssh_hosts.length || undefined}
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
          )}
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
                  ? `Скачайте репозиторий и импортируйте папки с Markdown через импорт заметок в ${APP_NAME}.`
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
  vaultPath,
  brainReady,
  applyBrain,
}: SettingsProps & {
  account: AccountProps;
  vaultPath: string;
  brainReady: boolean;
  applyBrain: () => Promise<boolean>;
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
    <div className="protection-page">
      <CloudBackup {...account} />
      <section className="settings-card settings-local">
        <h3>Локальная папка памяти</h3>
        <code>{vaultPath}</code>
        <div className="settings-option">
          <div>
            <strong>Структура Brain</strong>
            <small>
              Папки для входящих, проектов, заметок о себе и дневника.
            </small>
          </div>
          {brainReady ? (
            <span className="settings-ready">
              <Check size={15} /> Применена
            </span>
          ) : (
            <button
              className="pill"
              disabled={busy}
              onClick={() => void applyBrain()}
            >
              Применить
            </button>
          )}
        </div>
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
