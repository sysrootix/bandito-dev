import { useState } from "react";
import {
  Check,
  GitBranch,
  Link2,
  LoaderCircle,
  Plus,
  RefreshCw,
  Search,
  Unplug,
} from "lucide-react";
import { APP_NAME } from "../config/brand";
import { githubSlug } from "../lib/githubAddress";
import { formatLocaleTag, useI18n, type Locale } from "../lib/i18n";
import type { GithubDiscovery, LinkedRepo } from "../lib/model";
import type { LinkedRepoController } from "../lib/useLinkedRepos";
import { RaccoonProgress } from "./RaccoonProgress";
import { BrandIcon } from "./BrandIcons";
import { Modal } from "./shared";
import "./github-repo.css";

type Mode = "connect" | "manage";
const noteForms = new Intl.PluralRules("ru");

function formatWhen(
  date: string,
  locale: Locale,
  tr: (ru: string, en: string) => string,
) {
  const time = Date.parse(date);
  if (!Number.isFinite(time)) return "";
  const minutes = Math.max(0, Math.floor((Date.now() - time) / 60000));
  if (minutes < 1) return tr("Сейчас", "Just now");
  if (minutes < 60) return tr(`${minutes} мин назад`, `${minutes} min ago`);
  if (minutes < 1440) {
    const hours = Math.floor(minutes / 60);
    return tr(`${hours} ч назад`, `${hours} hr ago`);
  }
  return new Date(time).toLocaleDateString(formatLocaleTag(locale), {
    day: "numeric",
    month: "short",
  });
}

export function RepoStatus({
  repo,
  syncing,
  schedule,
}: {
  repo: LinkedRepo;
  syncing: boolean;
  schedule?: string;
}) {
  const { tr, locale } = useI18n();
  const syncLabels = {
    pending: tr("Ожидает синхронизации", "Pending sync"),
    syncing: tr("Синхронизируем…", "Syncing…"),
    synced: tr("Синхронизировано", "Synced"),
    error: tr("Ошибка синхронизации", "Sync error"),
  };
  const form = noteForms.select(repo.noteCount);
  const count =
    locale === "en"
      ? `${repo.noteCount} ${repo.noteCount === 1 ? "note" : "notes"}`
      : repo.noteCount +
        " " +
        (form === "one" ? "заметка" : form === "few" ? "заметки" : "заметок");
  const status = syncing ? "syncing" : repo.status;
  return (
    <div className="repo-status">
      <span className="repo-badge" data-status={status}>
        {syncLabels[status]}
      </span>
      <span>{count}</span>
      {schedule && <span className="repo-schedule-badge">{schedule}</span>}
      {repo.lastSyncedAt && (
        <time
          dateTime={repo.lastSyncedAt}
          title={new Date(repo.lastSyncedAt).toLocaleString(
            formatLocaleTag(locale),
          )}
        >
          {tr("Обновлено", "Updated")}{" "}
          {formatWhen(repo.lastSyncedAt, locale, tr).toLowerCase()}
        </time>
      )}
    </div>
  );
}

export function GitHubRepoModal({
  github,
  linked,
  initialMode,
  close,
}: {
  github: GithubDiscovery | null;
  linked: LinkedRepoController;
  initialMode: Mode;
  close: () => void;
}) {
  const { tr } = useI18n();
  const [mode, setMode] = useState<Mode>(initialMode);
  const [manual, setManual] = useState(false);
  const [query, setQuery] = useState("");
  const [address, setAddress] = useState("");
  const [selected, setSelected] = useState("");
  const [disconnectId, setDisconnectId] = useState("");
  const [removeNotes, setRemoveNotes] = useState(false);
  const { repos, pending, error, listError } = linked;
  const actionError =
    mode === "manage" && repos.some((repo) => repo.lastError === error)
      ? ""
      : error;
  const isLinked = (slug: string) =>
    repos.some((repo) => repo.slug.toLowerCase() === slug.toLowerCase());
  const matches =
    github?.repos.filter((repo) =>
      repo.toLowerCase().includes(query.trim().toLowerCase()),
    ) ?? [];
  const manualSlug = githubSlug(address);
  const target = manual ? address.trim() : selected;
  const slug = manual ? manualSlug : selected;
  const invalid = manual && address.trim() && !manualSlug;
  const connect = async () => {
    if (!slug || isLinked(slug)) return;
    if (await linked.connect(target)) {
      setSelected("");
      setAddress("");
      setMode("manage");
    }
  };
  function switchMode(next: Mode) {
    setMode(next);
    setDisconnectId("");
    setRemoveNotes(false);
    linked.clearError();
  }
  return (
    <Modal title={tr("GitHub репозиторий", "GitHub Repository")} close={close}>
      <div className="repo-dialog">
        {linked.stage && <RaccoonProgress repoStage={linked.stage} />}
        {mode === "connect" ? (
          <>
            <div className="repo-lead">
              <span className="links-glyph">
                <BrandIcon id="github" size={25} />
              </span>
              <p>
                {tr(
                  `${APP_NAME} сохранит дерево папок и включит двустороннюю синхронизацию: правки здесь попадут на GitHub, а коммиты с GitHub появятся здесь.`,
                  `${APP_NAME} preserves your folder tree and enables two-way sync: edits here push to GitHub, and commits on GitHub appear here.`,
                )}
              </p>
            </div>
            <div
              className="repo-tabs"
              role="group"
              aria-label={tr("Способ подключения", "Connection method")}
            >
              <button
                aria-pressed={!manual}
                onClick={() => {
                  setManual(false);
                  linked.clearError();
                }}
              >
                {tr("Мои репозитории", "My repositories")}
              </button>
              <button
                aria-pressed={manual}
                onClick={() => {
                  setManual(true);
                  linked.clearError();
                }}
              >
                {tr("По ссылке", "By URL")}
              </button>
            </div>
            <form
              onSubmit={(e) => {
                e.preventDefault();
                void connect();
              }}
            >
              {manual ? (
                <div className="fields">
                  <label>
                    {tr(
                      "Адрес GitHub (HTTPS или SSH)",
                      "GitHub URL (HTTPS or SSH)",
                    )}
                    <input
                      placeholder="https://github.com/owner/brain.git"
                      spellCheck={false}
                      autoCapitalize="none"
                      value={address}
                      onChange={(e) => {
                        setAddress(e.target.value);
                        linked.clearError();
                      }}
                    />
                  </label>
                  {invalid && (
                    <p className="repo-hint">
                      {tr(
                        "Проверьте адрес. Например, git@github.com:owner/brain.git",
                        "Check the URL. For example, git@github.com:owner/brain.git",
                      )}
                    </p>
                  )}
                  {manualSlug && isLinked(manualSlug) && (
                    <p className="repo-hint">
                      {tr(
                        "Этот репозиторий уже подключён.",
                        "This repository is already connected.",
                      )}
                    </p>
                  )}
                </div>
              ) : (
                <>
                  <label className="search-input">
                    <Search size={15} />
                    <input
                      aria-label={tr("Поиск репозиториев", "Search repositories")}
                      placeholder={tr("Найти репозиторий", "Find a repository")}
                      value={query}
                      onChange={(e) => {
                        setQuery(e.target.value);
                        setSelected("");
                      }}
                    />
                  </label>
                  <div
                    className="repo-choices"
                    role="group"
                    aria-label={tr("Репозитории GitHub", "GitHub repositories")}
                  >
                    {matches.map((repo) => (
                      <button
                        type="button"
                        className="repo-choice"
                        key={repo}
                        aria-pressed={selected === repo}
                        disabled={isLinked(repo) || !!pending}
                        onClick={() => {
                          setSelected(repo);
                          linked.clearError();
                        }}
                      >
                        <GitBranch size={15} />
                        <span>{repo}</span>
                        {isLinked(repo) ? (
                          <small>{tr("Подключён", "Connected")}</small>
                        ) : (
                          selected === repo && <Check size={15} />
                        )}
                      </button>
                    ))}
                    {!matches.length && (
                      <p className="repo-hint">
                        {!github
                          ? tr(
                              "Ищем доступные репозитории…",
                              "Looking for available repositories…",
                            )
                          : query.trim()
                            ? tr("Совпадений нет.", "No matches found.")
                            : github.authenticated
                              ? tr(
                                  "Список репозиториев пуст. Подключите репозиторий по ссылке.",
                                  "No repositories found. Connect a repository by URL.",
                                )
                              : tr(
                                  "Чтобы увидеть свои репозитории, войдите в GitHub CLI или подключите репозиторий по ссылке.",
                                  "Sign in to GitHub CLI to see your repositories, or connect one by URL.",
                                )}
                      </p>
                    )}
                  </div>
                </>
              )}
              <div className="repo-actions">
                <button
                  className="primary"
                  disabled={!slug || isLinked(slug) || !!pending}
                >
                  {pending === "connect" ? (
                    <LoaderCircle size={15} className="links-spin" />
                  ) : (
                    <Link2 size={15} />
                  )}
                  {pending === "connect"
                    ? tr("Подключаем…", "Connecting…")
                    : repos.length
                      ? tr(
                          "Подключить ещё репозиторий",
                          "Connect another repository",
                        )
                      : tr("Подключить репозиторий", "Connect repository")}
                </button>
                {repos.length > 0 && (
                  <button
                    type="button"
                    disabled={!!pending}
                    className="links-action secondary"
                    onClick={() => switchMode("manage")}
                  >
                    {tr("Управление", "Manage")}
                  </button>
                )}
              </div>
            </form>
          </>
        ) : (
          <>
            <div className="repo-managed">
              {repos.length === 0 && !listError && (
                <p className="repo-hint">
                  {tr(
                    "Подключённых репозиториев пока нет.",
                    "No connected repositories yet.",
                  )}
                </p>
              )}
              {repos.map((repo) => (
                <article key={repo.id} className="repo-entry">
                  <div className="repo-entry-title">
                    <BrandIcon id="github" size={18} />
                    <strong>{repo.slug}</strong>
                  </div>
                  <RepoStatus repo={repo} syncing={pending === repo.id} />
                  {repo.lastError && (
                    <p className="repo-error">{repo.lastError}</p>
                  )}
                  {disconnectId === repo.id ? (
                    <div className="repo-confirm">
                      <label>
                        <input
                          type="checkbox"
                          checked={removeNotes}
                          disabled={!!pending}
                          onChange={(e) => setRemoveNotes(e.target.checked)}
                        />
                        {tr(
                          `Удалить импортированные заметки из ${APP_NAME}`,
                          `Remove imported notes from ${APP_NAME}`,
                        )}
                      </label>
                      <div className="repo-actions">
                        <button
                          className="links-action secondary"
                          disabled={!!pending}
                          onClick={async () => {
                            if (await linked.disconnect(repo.id, removeNotes))
                              setDisconnectId("");
                          }}
                        >
                          {pending === "disconnect:" + repo.id
                            ? tr("Отключаем…", "Disconnecting…")
                            : tr(
                                "Подтвердить отключение",
                                "Confirm disconnect",
                              )}
                        </button>
                        <button
                          className="links-inline"
                          disabled={!!pending}
                          onClick={() => setDisconnectId("")}
                        >
                          {tr("Отмена", "Cancel")}
                        </button>
                      </div>
                    </div>
                  ) : (
                    <div className="repo-actions">
                      <button
                        disabled={!!pending}
                        className="links-action secondary"
                        onClick={() => void linked.sync(repo.id)}
                      >
                        <RefreshCw
                          size={14}
                          className={pending === repo.id ? "links-spin" : ""}
                        />{" "}
                        {tr("Синхронизировать", "Sync")}
                      </button>
                      <button
                        disabled={!!pending}
                        className="links-inline"
                        onClick={() => {
                          setDisconnectId(repo.id);
                          setRemoveNotes(false);
                          linked.clearError();
                        }}
                      >
                        <Unplug size={14} /> {tr("Отключить", "Disconnect")}
                      </button>
                    </div>
                  )}
                </article>
              ))}
            </div>
            <button
              className="primary"
              disabled={!!pending}
              onClick={() => switchMode("connect")}
            >
              <Plus size={15} />{" "}
              {repos.length
                ? tr("Подключить ещё репозиторий", "Connect another repository")
                : tr("Подключить репозиторий", "Connect repository")}
            </button>
          </>
        )}
        {actionError && (
          <p className="repo-error" role="alert">
            {actionError}
          </p>
        )}
        {listError && (
          <p className="repo-error" role="alert">
            {listError}{" "}
            <button
              className="links-inline"
              onClick={() => void linked.refresh().catch(() => {})}
            >
              {tr("Повторить", "Retry")}
            </button>
          </p>
        )}
      </div>
    </Modal>
  );
}
