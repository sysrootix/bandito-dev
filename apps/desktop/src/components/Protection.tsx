import { VaultProtection } from "./VaultProtection";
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
import { formatLocaleTag, useI18n } from "../lib/i18n";
import { usePlatform } from "../lib/platform";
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

function CloudBackup({
  busy,
  session,
  sync,
  reload,
}: AccountProps & { reload: () => Promise<void> }) {
  const { tr, locale } = useI18n();
  const { isMac } = usePlatform();
  const [error, setError] = useState("");
  const [success, setSuccess] = useState("");
  const [resolving, setResolving] = useState<"" | "push" | "pull">("");
  const isConflict = error.includes("Копии памяти различаются");
  const isWorking = busy || !!resolving;
  const progressLabel =
    resolving === "pull"
      ? tr("Загружаем копию из облака…", "Downloading copy from cloud…")
      : resolving === "push"
        ? tr("Отправляем копию в облако…", "Uploading copy to cloud…")
        : tr("Синхронизируем с облаком…", "Syncing with cloud…");

  async function syncNow() {
    setError("");
    setSuccess("");
    try {
      await sync();
    } catch (cause) {
      setError(errorMessage(cause));
    }
  }
  async function resolveConflict(direction: "push" | "pull") {
    setResolving(direction);
    setError("");
    setSuccess("");
    try {
      const result = await backend.cloudSyncResolve(direction);
      window.dispatchEvent(
        new CustomEvent("bandito-cloud-synced", { detail: result }),
      );
      if (direction === "pull") {
        await reload();
      }
      await sync();
      setSuccess(
        direction === "pull"
          ? tr(
              `Загружено из облака · версия v${result.version}`,
              `Downloaded from cloud · v${result.version}`,
            )
          : tr(
              `Отправлено в облако · версия v${result.version}`,
              `Uploaded to cloud · v${result.version}`,
            ),
      );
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
      ? updatedAt.toLocaleString(formatLocaleTag(locale), {
          day: "numeric",
          month: "short",
          hour: "2-digit",
          minute: "2-digit",
        })
      : null;
  const syncLabel = isWorking
    ? progressLabel
    : error
      ? tr("Не удалось обновить копию", "Couldn't update backup")
      : hasCopy
        ? isDesktop
          ? tr("Копия в облаке", "Backed up in cloud")
          : tr("Демо-копия в этом окне", "Demo backup in this window")
        : tr("Первая копия ещё не создана", "No backup created yet");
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
              isWorking ? "pending" : error ? "error" : hasCopy ? "saved" : "new"
            }
          >
            <i aria-hidden="true" />
            <span>
              {syncLabel}
              {hasCopy && !isWorking && !error && copyDate && (
                <time dateTime={session.updated_at ?? undefined}>
                  {" "}
                  · {copyDate}
                </time>
              )}
            </span>
          </p>
          {isWorking && (
            <div
              className="cloud-progress"
              role="progressbar"
              aria-busy="true"
              aria-label={progressLabel}
            >
              <div className="cloud-progress-track">
                <div className="cloud-progress-bar" />
              </div>
              <span className="cloud-progress-label">{progressLabel}</span>
            </div>
          )}
          {success && !isWorking && !error && (
            <p className="protection-cloud-success" role="status">
              <Check size={14} aria-hidden="true" />
              <span>{success}</span>
            </p>
          )}
          <div className="protection-actions">
            <button
              className="primary"
              disabled={isWorking}
              onClick={syncNow}
            >
              <RefreshCw
                size={15}
                className={isWorking ? "protection-spin" : ""}
              />
              {isWorking
                ? tr("Синхронизация…", "Syncing…")
                : tr("Синхронизировать сейчас", "Sync now")}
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
                disabled={isWorking}
                onClick={() => void resolveConflict("push")}
              >
                {resolving === "push"
                  ? tr("Отправляем…", "Uploading…")
                  : isMac
                    ? tr(
                        "Отправить копию с этого Mac",
                        "Upload copy from this Mac",
                      )
                    : tr(
                        "Отправить копию с этого компьютера",
                        "Upload copy from this computer",
                      )}
              </button>
              <button
                disabled={isWorking}
                onClick={() => void resolveConflict("pull")}
              >
                {resolving === "pull"
                  ? tr("Загружаем…", "Downloading…")
                  : tr("Загрузить из облака", "Download from cloud")}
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
  const { tr } = useI18n();
  const { isMac } = usePlatform();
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
      setFeedback({
        area: target === "github" ? "github" : "ssh",
        message: tr("Копия отключена.", "Backup disconnected."),
        error: "",
      });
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
        throw new Error(
          tr("Проверьте адрес репозитория.", "Check the repository address."),
        );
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
            tr("Репозиторий создан. ", "Repository created. ") +
              (created.sync_error ||
                tr("Не удалось отправить копию.", "Couldn't push backup.")),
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
          ? tr("Копия синхронизирована.", "Backup synced.")
          : tr(
              "Демо-копия обновлена в этом окне.",
              "Demo backup updated in this window.",
            ),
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
              {!isDesktop && tr("Демо-копия · ", "Demo backup · ")}
              {backup.synced
                ? tr("Копия актуальна", "Up to date")
                : tr("Ожидает синхронизации", "Pending sync")}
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
            {isSyncing
              ? tr("Синхронизация…", "Syncing…")
              : tr("Синхронизировать", "Sync")}
          </button>
          <button
            type="button"
            className="pill"
            disabled={!!action}
            aria-expanded={isEditing}
            onClick={toggleEdit}
          >
            {isEditing
              ? tr("Скрыть настройки", "Hide settings")
              : tr("Изменить", "Edit")}
          </button>
          <button
            type="button"
            className="protection-disconnect"
            disabled={!!action}
            onClick={() => void disconnect(target)}
          >
            {tr("Отключить", "Disconnect")}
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
            <strong>{tr("Дополнительные копии", "Additional backups")}</strong>
            <small>
              {tr(
                "Для продвинутых · GitHub и свой сервер",
                "Advanced · GitHub and personal server",
              )}
            </small>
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
              {tr("Какие заметки копировать", "Which notes to back up")}{" "}
              <ChevronDown size={13} />
            </summary>
            <div className="protection-selection-body">
              <p className="protection-caption">
                {tr(
                  "Общие заметки входят в обе копии. Приватные можно выбрать по одной.",
                  "Shared notes are included in both backups. Private notes can be selected individually.",
                )}
              </p>
              {selectionLoaded && privateNotes.length === 0 && (
                <p className="protection-empty">
                  {tr("Приватных заметок пока нет.", "No private notes yet.")}
                </p>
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
            <h2>{tr("Личный GitHub", "Personal GitHub")}</h2>
            {refreshDiscovery && (
              <button
                className="pill protection-refresh"
                disabled={!!action}
                onClick={refresh}
                aria-label={tr(
                  "Обновить список GitHub и серверов",
                  "Refresh GitHub and server list",
                )}
              >
                <RefreshCw size={13} />
                <span>
                  {action === "refresh"
                    ? tr("Проверяем…", "Checking…")
                    : tr("Обновить", "Refresh")}
                </span>
              </button>
            )}
          </div>
          <p className="protection-description">
            {tr(
              "Храните копию памяти в закрытом репозитории своего GitHub. Доступ к ней будет у вас и у тех, кого вы пригласите.",
              "Keep a backup of your memory in a private GitHub repository. Only you and people you invite will have access.",
            )}
          </p>
          {!githubConnected && (
            <p className="muted">
              {!github
                ? tr(
                    "Ищем GitHub на компьютере…",
                    "Looking for GitHub on this computer…",
                  )
                : github.authenticated
                  ? `${tr("GitHub подключён", "GitHub connected")}${github.username ? " · @" + github.username : ""}`
                  : github.gh_installed
                    ? tr(
                        "Чтобы выбрать закрытый репозиторий из списка, войдите через GitHub CLI. Также можно вставить адрес вручную.",
                        "Sign in with GitHub CLI to pick a private repository from the list, or paste an address manually.",
                      )
                    : tr(
                        "Вставьте адрес закрытого репозитория. Чтобы создать новый прямо здесь, подключите GitHub CLI.",
                        "Paste a private repository URL. Connect GitHub CLI to create a new one right here.",
                      )}
            </p>
          )}
          {renderConnectedCard("github")}
          {(!githubConnected || editingGithub) && (
            <fieldset disabled={!!action} className="fields protection-controls">
              {githubConnected && (
                <p className="muted protection-edit-hint">
                  {github?.authenticated
                    ? tr(
                        `GitHub подключён${github.username ? " · @" + github.username : ""}. Выберите другой репозиторий или укажите адрес вручную.`,
                        `GitHub connected${github.username ? " · @" + github.username : ""}. Pick another repository or enter an address manually.`,
                      )
                    : tr(
                        "Укажите новый адрес закрытого репозитория.",
                        "Enter a new private repository URL.",
                      )}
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
                      {tr(
                        "Новый приватный репозиторий",
                        "New private repository",
                      )}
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
                      {tr(
                        "Создать приватный репозиторий",
                        "Create private repository",
                      )}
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
                        <label htmlFor="github-repo">
                          {tr("Выбрать существующий", "Choose existing")}
                        </label>
                        <SelectDropdown
                          id="github-repo"
                          label={tr("Выбрать существующий", "Choose existing")}
                          value={repo}
                          disabled={!!action}
                          onChange={setRepo}
                          options={[
                            {
                              value: "",
                              label: tr("Выберите из списка", "Choose from list"),
                            },
                            ...repos.map((slug) => ({
                              value: slug,
                              label: slug,
                              icon: <Github size={15} />,
                            })),
                          ]}
                        />
                      </div>
                      <button className="pill" disabled={!repos.includes(repo)}>
                        {tr("Подключить", "Connect")}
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
                  {tr(
                    "Указать адрес GitHub вручную",
                    "Enter GitHub URL manually",
                  )}{" "}
                  <ChevronDown size={13} />
                </summary>
                <form
                  className="protection-inline"
                  onSubmit={(event) => {
                    event.preventDefault();
                    void attach("github", githubAddress);
                  }}
                >
                  <label>
                    {tr(
                      "Адрес приватного репозитория",
                      "Private repository URL",
                    )}
                    <input
                      required
                      spellCheck={false}
                      autoCapitalize="none"
                      placeholder={tr(
                        "https://github.com/имя/память.git",
                        "https://github.com/username/memory.git",
                      )}
                      value={githubAddress}
                      onChange={(e) => setGithubAddress(e.target.value)}
                    />
                  </label>
                  <button
                    className="pill"
                    disabled={!isGithubAddress(githubAddress.trim())}
                  >
                    {tr("Синхронизировать", "Sync")}
                  </button>
                </form>
              </details>
            </fieldset>
          )}
          {action === "github" && (
            <p role="status">
              {tr("Подключаем репозиторий…", "Connecting repository…")}
            </p>
          )}
          {notice("github")}
          {retryUrl && (
            <button
              className="pill"
              disabled={!!action}
              onClick={() => void attach("github", retryUrl, "list")}
            >
              {tr("Повторить отправку", "Retry push")}
            </button>
          )}
        </section>
        <section className="backup protection-block">
          <div className="section-line">
            <Server size={19} />
            <h2>{tr("Свой сервер · VPS / SSH", "Personal server · VPS / SSH")}</h2>
          </div>
          <p className="protection-description">
            {tr(
              `Выберите сервер с установленным Git. Если по указанному SSH-пути ещё нет репозитория, ${APP_NAME} создаст его при подключении.`,
              `Pick a server with Git installed. If there is no repository at the SSH path yet, ${APP_NAME} will create one when connecting.`,
            )}
          </p>
          {!vpsConnected && (
            <p className="muted">
              {!discovery
                ? tr("Ищем сохранённые серверы…", "Looking for saved servers…")
                : discovery.ssh_hosts.length
                  ? tr(
                      "Нашли сохранённые подключения на этом компьютере. Выберите сервер.",
                      "Found saved SSH connections on this computer. Pick a server.",
                    )
                  : tr(
                      "Сохранённых подключений пока нет. Введите адрес сервера вручную.",
                      "No saved SSH connections yet. Enter a server address manually.",
                    )}
            </p>
          )}
          {renderConnectedCard("vps")}
          {(!vpsConnected || editingVps) && (
            <fieldset disabled={!!action} className="fields protection-controls">
              {!!discovery?.ssh_hosts.length && (
                <div className="protection-repo-field">
                  <label htmlFor="ssh-host">
                    {tr("Сохранённый сервер", "Saved server")}
                  </label>
                  <SelectDropdown
                    id="ssh-host"
                    label={tr("Сохранённый сервер", "Saved server")}
                    placeholder={tr("Выберите сервер", "Select a server")}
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
                      ? tr(
                          `Путь к репозиторию на ${alias}`,
                          `Repository path on ${alias}`,
                        )
                      : tr("Путь к репозиторию", "Repository path")}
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
                    {tr("Подключить и синхронизировать", "Connect & sync")}
                  </button>
                </form>
              )}
              {alias && !address && (
                <small className="muted">
                  {tr(
                    "Укажите путь от / или ~/ либо введите полный SSH-адрес вручную.",
                    "Enter a path starting with / or ~/, or enter a full SSH address manually.",
                  )}
                </small>
              )}
              <details
                className="protection-disclosure"
                open={!discovery?.ssh_hosts.length || undefined}
              >
                <summary>
                  {tr(
                    "Указать адрес сервера вручную",
                    "Enter server address manually",
                  )}{" "}
                  <ChevronDown size={13} />
                </summary>
                <form
                  className="protection-inline"
                  onSubmit={(event) => {
                    event.preventDefault();
                    void attach("ssh", sshAddress);
                  }}
                >
                  <label>
                    {tr(
                      "Адрес репозитория (SSH или HTTPS)",
                      "Repository URL (SSH or HTTPS)",
                    )}
                    <input
                      required
                      placeholder={tr(
                        "ssh://git@server/путь/память.git",
                        "ssh://git@server/path/memory.git",
                      )}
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
                    {tr("Синхронизировать", "Sync")}
                  </button>
                </form>
              </details>
            </fieldset>
          )}
          {action === "ssh" && (
            <p role="status">{tr("Подключаем сервер…", "Connecting server…")}</p>
          )}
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
              <strong>
                {isMac
                  ? tr(
                      "Проверить восстановление при потере Mac",
                      "Verify recovery if your Mac is lost",
                    )
                  : tr(
                      "Проверить восстановление при потере компьютера",
                      "Verify recovery if your computer is lost",
                    )}
              </strong>
              <small>
                {tr(
                  "Как вернуть память на новом компьютере",
                  "How to restore your memory on a new computer",
                )}
              </small>
            </span>
            <ChevronDown size={15} />
          </summary>
          <ol>
            <li>
              <strong>{tr("Проверьте копию", "Check your backup")}</strong>
              <small>
                {!isDesktop
                  ? tr(
                      "В деморежиме копия хранится только в этом окне.",
                      "In demo mode, the backup is stored only in this window.",
                    )
                  : hasCloudCopy
                    ? tr(
                        "У вашего аккаунта есть облачная копия.",
                        "Your account has a cloud backup.",
                      )
                    : confirmed
                      ? tr(
                          "Дополнительное хранилище подтвердило синхронизацию.",
                          "Your secondary backup confirmed sync.",
                        )
                      : tr(
                          "Перед переносом нажмите «Синхронизировать сейчас», чтобы создать облачную копию.",
                          'Before migrating, click "Sync now" to create a cloud backup.',
                        )}
              </small>
            </li>
            <li>
              <strong>
                {tr("На новом компьютере", "On your new computer")}
              </strong>
              <small>
                {confirmed && !hasCloudCopy
                  ? tr(
                      `Скачайте репозиторий и импортируйте папки с Markdown через импорт заметок в ${APP_NAME}.`,
                      `Clone the repository and import the Markdown folders using note import in ${APP_NAME}.`,
                    )
                  : tr(
                      `Для восстановления из облака откройте ${APP_NAME}, войдите в тот же аккаунт и нажмите «Синхронизировать сейчас».`,
                      `To restore from the cloud, open ${APP_NAME}, sign in to the same account, and click "Sync now".`,
                    )}
              </small>
            </li>
            <li>
              <strong>{tr("Проверьте содержимое", "Verify your data")}</strong>
              <small>
                {tr(
                  "Проверьте последнюю запись и список задач. Для зашифрованных секретов понадобится отдельно сохранённый ключ.",
                  "Check your latest note and task list. Encrypted secrets require your separately saved recovery key.",
                )}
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
  const { tr } = useI18n();
  const { supportsBiometrics } = usePlatform();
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
      <CloudBackup {...account} reload={reload} />
      <section className="settings-card settings-local">
        <h3>{tr("Локальная папка памяти", "Local memory folder")}</h3>
        <code>{vaultPath}</code>
        <div className="settings-option">
          <div>
            <strong>{tr("Структура Brain", "Brain structure")}</strong>
            <small>
              {tr(
                "Папки для входящих, проектов, заметок о себе и дневника.",
                "Folders for inbox, projects, personal notes, and journal.",
              )}
            </small>
          </div>
          {brainReady ? (
            <span className="settings-ready">
              <Check size={15} /> {tr("Применена", "Applied")}
            </span>
          ) : (
            <button
              className="pill"
              disabled={busy}
              onClick={() => void applyBrain()}
            >
              {tr("Применить", "Apply")}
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
          <h2>{tr("Приватность и пароли", "Privacy & passwords")}</h2>
        </div>
        {supportsBiometrics && (
          <div className="setting-row protection-biometric">
            <span className="glyph">
              <Fingerprint />
            </span>
            <div className="row-copy">
              <strong>Touch ID</strong>
              <small>
                {tr(
                  "Подтверждать сохранение ключей отпечатком пальца",
                  "Confirm saving keys with your fingerprint",
                )}
              </small>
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
        )}
        {isDesktop && <VaultProtection key={vaultPath + account.session.signed_in} localLock={!supportsBiometrics} signedIn={account.session.signed_in} />}
        <div className="protection-keys-heading">
          <h3>{tr("Сохранённые ключи", "Saved keys")}</h3>
          <button className="pill" onClick={() => setModal(true)}>
            <Plus size={14} />
            {tr("Добавить ключ", "Add key")}
          </button>
        </div>
        <p className="protection-key-privacy">
          {tr(
            `${APP_NAME} шифрует ключи на этом устройстве. Доступ агентов к отдельным учётным записям можно включить в разделе «Пароли».`,
            `${APP_NAME} encrypts keys on this device. You can grant agents access to specific credentials in Passwords.`,
          )}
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
          <div className="protection-empty">
            {tr("Пока нет сохранённых ключей.", "No saved keys yet.")}
          </div>
        )}
      </section>
      {modal && (
        <Modal title={tr("Добавить ключ", "Add key")} close={close}>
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
                ? tr(
                    "Ключ хранится в зашифрованном виде на этом устройстве.",
                    "The key is stored encrypted on this device.",
                  )
                : tr(
                    "В деморежиме сохраняются только название и описание. Используйте пример ключа.",
                    "In demo mode, only the name and description are saved. Use a sample key.",
                  )}
            </p>
            <label>
              {tr("Название", "Name")}
              <input
                autoFocus
                value={name}
                onChange={(e) => setName(e.target.value)}
              />
            </label>
            <label>
              {tr("Ключ или пароль", "Key or password")}
              <input
                type="password"
                autoComplete="new-password"
                value={value}
                onChange={(e) => setValue(e.target.value)}
              />
            </label>
            <label>
              {tr("Описание", "Description")}
              <input value={note} onChange={(e) => setNote(e.target.value)} />
            </label>
            {error && <p role="alert">{error}</p>}
            <button
              className="primary"
              disabled={pending || !name.trim() || !value}
            >
              <Check size={15} />
              {tr("Сохранить ключ", "Save key")}
            </button>
          </form>
        </Modal>
      )}
    </div>
  );
}
