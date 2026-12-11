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
import type { GithubDiscovery, LinkedRepo } from "../lib/model";
import type { LinkedRepoController } from "../lib/useLinkedRepos";
import { RaccoonProgress } from "./RaccoonProgress";
import { BrandIcon } from "./BrandIcons";
import { Modal, when } from "./shared";
import "./github-repo.css";

type Mode = "connect" | "manage";
const noteForms = new Intl.PluralRules("ru");
const syncLabels = {
  pending: "Ожидает синхронизации",
  syncing: "Синхронизируем…",
  synced: "Синхронизировано",
  error: "Ошибка синхронизации",
};

export function RepoStatus({
  repo,
  syncing,
  schedule,
}: {
  repo: LinkedRepo;
  syncing: boolean;
  schedule?: string;
}) {
  const form = noteForms.select(repo.noteCount);
  const count =
    repo.noteCount +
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
          title={new Date(repo.lastSyncedAt).toLocaleString("ru-RU")}
        >
          Обновлено {when(repo.lastSyncedAt).toLowerCase()}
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
    <Modal title="GitHub репозиторий" close={close}>
      <div className="repo-dialog">
        {linked.stage && <RaccoonProgress repoStage={linked.stage} />}
        {mode === "connect" ? (
          <>
            <div className="repo-lead">
              <span className="links-glyph">
                <BrandIcon id="github" size={25} />
              </span>
              <p>
                {APP_NAME} сохранит дерево папок и включит двустороннюю
                синхронизацию: правки здесь попадут на GitHub, а коммиты с
                GitHub появятся здесь.
              </p>
            </div>
            <div
              className="repo-tabs"
              role="group"
              aria-label="Способ подключения"
            >
              <button
                aria-pressed={!manual}
                onClick={() => {
                  setManual(false);
                  linked.clearError();
                }}
              >
                Мои репозитории
              </button>
              <button
                aria-pressed={manual}
                onClick={() => {
                  setManual(true);
                  linked.clearError();
                }}
              >
                По ссылке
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
                    Адрес GitHub (HTTPS или SSH)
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
                      Проверьте адрес. Например, git@github.com:owner/brain.git
                    </p>
                  )}
                  {manualSlug && isLinked(manualSlug) && (
                    <p className="repo-hint">Этот репозиторий уже подключён.</p>
                  )}
                </div>
              ) : (
                <>
                  <label className="search-input">
                    <Search size={15} />
                    <input
                      aria-label="Поиск репозиториев"
                      placeholder="Найти репозиторий"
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
                    aria-label="Репозитории GitHub"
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
                          <small>Подключён</small>
                        ) : (
                          selected === repo && <Check size={15} />
                        )}
                      </button>
                    ))}
                    {!matches.length && (
                      <p className="repo-hint">
                        {!github
                          ? "Ищем доступные репозитории…"
                          : query.trim()
                            ? "Совпадений нет."
                            : github.authenticated
                              ? "Список репозиториев пуст. Подключите репозиторий по ссылке."
                              : "Чтобы увидеть свои репозитории, войдите в GitHub CLI или подключите репозиторий по ссылке."}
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
                    ? "Подключаем…"
                    : repos.length
                      ? "Подключить ещё репозиторий"
                      : "Подключить репозиторий"}
                </button>
                {repos.length > 0 && (
                  <button
                    type="button"
                    disabled={!!pending}
                    className="links-action secondary"
                    onClick={() => switchMode("manage")}
                  >
                    Управление
                  </button>
                )}
              </div>
            </form>
          </>
        ) : (
          <>
            <div className="repo-managed">
              {repos.length === 0 && !listError && (
                <p className="repo-hint">Подключённых репозиториев пока нет.</p>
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
                        Удалить импортированные заметки из {APP_NAME}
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
                            ? "Отключаем…"
                            : "Подтвердить отключение"}
                        </button>
                        <button
                          className="links-inline"
                          disabled={!!pending}
                          onClick={() => setDisconnectId("")}
                        >
                          Отмена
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
                        Синхронизировать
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
                        <Unplug size={14} /> Отключить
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
                ? "Подключить ещё репозиторий"
                : "Подключить репозиторий"}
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
              Повторить
            </button>
          </p>
        )}
      </div>
    </Modal>
  );
}
