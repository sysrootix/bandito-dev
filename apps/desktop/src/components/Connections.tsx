import { useRef, useState } from "react";
import {
  AudioLines,
  Blocks,
  CalendarDays,
  Check,
  ChevronRight,
  Cpu,
  Download,
  FileText,
  FolderOpen,
  Link2,
  LockKeyhole,
  MessageCircle,
  Notebook,
  Podcast,
  RefreshCw,
  Send,
  Sparkles,
  Terminal,
  Unplug,
} from "lucide-react";
import { backend } from "../lib/backend";
import type { DiscoveryReport, Topic, VaultSettings } from "../lib/model";
import "./connections.css";
import { errorMessage, Modal, Toggle } from "./shared";
export type SettingsProps = {
  settings: VaultSettings;
  save: (s: VaultSettings) => Promise<boolean>;
  busy: boolean;
};
const providerIcons = [AudioLines, MessageCircle, Sparkles, Cpu];
const sourceIcons = [Podcast, Send, Notebook, FileText, CalendarDays];
type FoundTool = DiscoveryReport["ai_tools"][number];

function ScopeChips({
  name,
  topics,
  selected,
  disabled,
  change,
}: {
  name: string;
  topics: Topic[];
  selected: string[];
  disabled: boolean;
  change: (ids: string[]) => void;
}) {
  return (
    <div
      className="permission-chips"
      role="group"
      aria-label={`Темы для ${name}`}
    >
      {topics.map((topic) => {
        const allowed = selected.includes(topic.id);
        return (
          <button
            key={topic.id}
            className={allowed ? "permitted" : ""}
            aria-pressed={allowed}
            disabled={disabled}
            aria-label={`${name} · ${topic.title}`}
            onClick={() =>
              change(
                allowed
                  ? selected.filter((id) => id !== topic.id)
                  : [...selected, topic.id],
              )
            }
          >
            {allowed ? <Check size={12} /> : <LockKeyhole size={11} />}
            {topic.title}
          </button>
        );
      })}
    </div>
  );
}

type Run = (work: () => Promise<void>) => Promise<void>;
const toolIcons = {
  "claude-code": AudioLines,
  codex: Terminal,
  cursor: Sparkles,
  ollama: Cpu,
  granola: Podcast,
  "apple-notes": Notebook,
};

const russianPlurals = new Intl.PluralRules("ru");
function counted(count: number, one: string, few: string, many: string) {
  const form = russianPlurals.select(count);
  return `${count} ${form === "one" ? one : form === "few" ? few : many}`;
}

function DiscoveredRow({
  tool,
  topics,
  disabled,
  run,
  refresh,
  reload,
  report,
}: {
  tool: FoundTool;
  topics: Topic[];
  disabled: boolean;
  run: Run;
  refresh: () => Promise<void>;
  reload: () => Promise<void>;
  report: (message: string) => void;
}) {
  const [selected, setSelected] = useState<string[] | null>(null);
  const [draft, setDraft] = useState<string[] | null>(null);
  const [directory, setDirectory] = useState("");
  const [folderOpen, setFolderOpen] = useState(false);
  const [result, setResult] = useState("");
  const Icon = toolIcons[tool.id as keyof typeof toolIcons] ?? Blocks;
  const client = tool.kind === "ai" && tool.can_auto_connect;
  const granola = tool.id === "granola";
  const name =
    tool.id === "codex"
      ? "Codex"
      : tool.id === "apple-notes"
        ? "Заметки Apple"
        : tool.name;
  const selection = tool.connected ? draft : selected;
  const allowed = topics
    .filter((topic) =>
      selection ? selection.includes(topic.id) : !tool.connected,
    )
    .map((topic) => topic.id);
  const scopesVisible = client && (!tool.connected || draft !== null);

  const configure = () =>
    run(async () => {
      await backend.connectTool(tool.id, allowed);
      setSelected(allowed);
      setDraft(null);
      report(`Перезапустите ${name}, чтобы применить доступ к темам.`);
      await refresh();
    });
  const disconnect = () =>
    run(async () => {
      await backend.disconnectTool(tool.id);
      setDraft(null);
      report(`Подключение удалено. Перезапустите ${name}.`);
      await refresh();
    });
  const importMeetings = (path?: string) =>
    run(async () => {
      setResult("");
      try {
        const imported = await backend.importGranola(path);
        const calls = counted(
          imported.imported_notes,
          "созвон",
          "созвона",
          "созвонов",
        );
        const tasks = counted(
          imported.imported_tasks,
          "задача",
          "задачи",
          "задач",
        );
        const counts =
          imported.imported_notes || imported.imported_tasks
            ? `Загружено ${calls} и ${tasks} в тему «Созвоны».`
            : `Новых созвонов и задач нет. Проверено файлов — ${imported.scanned_files}.`;
        setResult(counts);
        setFolderOpen(false);
        report(counts);
      } finally {
        // The importer can have saved earlier meetings before a later file fails.
        await reload();
      }
    });

  let detail = "";
  if (granola)
    detail = tool.can_auto_connect
      ? "Найдена папка с экспортом встреч"
      : "Укажите папку с экспортом встреч";
  else if (!client)
    detail =
      tool.id === "apple-notes"
        ? "Автоматический импорт пока недоступен"
        : "Автоматическое подключение пока недоступно";

  return (
    <article className="found-tool">
      <div className="setting-row">
        <span className={`glyph found-glyph glyph-${tool.id}`}>
          <Icon />
        </span>
        <div className="row-copy">
          <div className="found-name">
            <strong>{name}</strong>
            <span
              className={
                "found-badge" + (tool.connected ? " tool-connected" : "")
              }
            >
              {tool.connected ? "Подключено" : "Найден на Mac"}
            </span>
          </div>
          {detail && <small>{detail}</small>}
        </div>
        {client && (
          <button
            className={
              tool.connected ? "found-action secondary-action" : "found-action"
            }
            disabled={disabled || (!tool.connected && !allowed.length)}
            aria-label={`${tool.connected ? "Отключить" : "Подключить"} ${name}`}
            onClick={tool.connected ? disconnect : configure}
          >
            {tool.connected ? <Unplug size={14} /> : <Link2 size={14} />}
            {tool.connected ? "Отключить" : "Подключить"}
          </button>
        )}
        {granola && (
          <button
            className="found-action"
            disabled={disabled}
            onClick={() =>
              tool.can_auto_connect ? importMeetings() : setFolderOpen(true)
            }
          >
            {tool.can_auto_connect ? (
              <Download size={14} />
            ) : (
              <FolderOpen size={14} />
            )}
            {tool.can_auto_connect ? "Импортировать созвоны" : "Указать папку"}
          </button>
        )}
      </div>
      {client && tool.connected && draft === null && (
        <button
          className="tool-detail-btn"
          disabled={disabled}
          onClick={() => setDraft(selected ?? [])}
        >
          Изменить доступ к темам
        </button>
      )}
      {scopesVisible && (
        <div className="tool-scopes">
          <p>
            {tool.connected
              ? "Выбранные темы заменят текущий список доступа."
              : "Доступ после подключения"}
          </p>
          <ScopeChips
            name={name}
            topics={topics}
            selected={allowed}
            disabled={disabled}
            change={tool.connected ? setDraft : setSelected}
          />
          {!allowed.length && <small>Выберите хотя бы одну тему.</small>}
          {tool.connected && (
            <div className="tool-buttons">
              <button
                className="found-action"
                disabled={disabled || !allowed.length}
                onClick={configure}
              >
                Сохранить доступ
              </button>
              <button
                className="subtle"
                disabled={disabled}
                onClick={() => setDraft(null)}
              >
                Отмена
              </button>
            </div>
          )}
        </div>
      )}
      {granola && folderOpen && (
        <form
          className="tool-folder"
          onSubmit={(event) => {
            event.preventDefault();
            if (directory.trim()) void importMeetings(directory.trim());
          }}
        >
          <label>
            Путь к папке с файлами Markdown
            <input
              value={directory}
              onChange={(event) => setDirectory(event.target.value)}
              placeholder="/Users/…/Documents/Granola"
              autoFocus
              required
              disabled={disabled}
            />
          </label>
          <div className="tool-buttons">
            <button
              className="found-action"
              disabled={disabled || !directory.trim()}
            >
              Импортировать созвоны
            </button>
            <button
              type="button"
              className="subtle"
              disabled={disabled}
              onClick={() => setFolderOpen(false)}
            >
              Отмена
            </button>
          </div>
        </form>
      )}
      {result && (
        <p className="import-result" role="status">
          <Check size={14} /> {result}
        </p>
      )}
    </article>
  );
}

export function Connections({
  topics,
  settings,
  save,
  busy,
  discovery,
  refreshDiscovery,
  reload,
  report,
}: SettingsProps & {
  topics: Topic[];
  discovery: DiscoveryReport | null;
  refreshDiscovery: () => Promise<void>;
  reload: () => Promise<void>;
  report: (message: string) => void;
}) {
  const [plugin, setPlugin] = useState("");
  const locked = useRef(false);
  const [working, setWorking] = useState(false);
  const [checking, setChecking] = useState(false);
  const disabled = busy || working;
  const run: Run = async (work) => {
    if (busy || locked.current) return;
    locked.current = true;
    setWorking(true);
    try {
      await work();
    } catch (error) {
      report(errorMessage(error));
    } finally {
      locked.current = false;
      setWorking(false);
    }
  };
  const installed = [
    ...(discovery?.ai_tools ?? []),
    ...(discovery?.apps ?? []),
  ].filter((tool) => tool.installed);
  const publicTopics = topics.filter((topic) => !topic.private_by_default);
  const chatProviders = settings.ai_connections.filter((ai) =>
    ["claude", "chatgpt", "gemini", "local"].includes(ai.id),
  );
  const changeAi = (
    id: string,
    patch: Partial<VaultSettings["ai_connections"][number]>,
  ) =>
    save({
      ...settings,
      ai_connections: settings.ai_connections.map((ai) => {
        if (ai.id !== id) return ai;
        const next = { ...ai, ...patch };
        const visible = ai.id === "local" ? topics : publicTopics;
        return {
          ...next,
          allowed_topics: visible
            .filter((topic) => next.allowed_topics.includes(topic.id))
            .map((topic) => topic.id),
        };
      }),
    });
  return (
    <div className="page">
      <h1>Связи</h1>
      <section data-tour="discovered-tools" aria-labelledby="found-on-mac">
        <div className="section-line discovery-heading">
          <h2 id="found-on-mac">Найдено на этом Mac</h2>
          <button
            className="subtle"
            disabled={disabled}
            onClick={() =>
              run(async () => {
                setChecking(true);
                try {
                  await refreshDiscovery();
                } finally {
                  setChecking(false);
                }
              })
            }
          >
            <RefreshCw size={14} />
            {checking ? "Проверяем…" : "Проверить снова"}
          </button>
        </div>
        <div className="found-tools" aria-busy={working}>
          {installed.map((tool) => (
            <DiscoveredRow
              key={tool.id}
              tool={tool}
              topics={publicTopics}
              disabled={disabled}
              run={run}
              refresh={refreshDiscovery}
              reload={reload}
              report={report}
            />
          ))}
          {!installed.length && (
            <p className="discovery-empty">
              {discovery
                ? "Поддерживаемых приложений пока не найдено."
                : "Список приложений пока недоступен."}
            </p>
          )}
        </div>
      </section>
      <section>
        <h2>Какие нейросети знают вашу память</h2>
        <p className="muted">
          Выберите темы для каждого помощника в чате памяти.
        </p>
        {chatProviders.map((ai, index) => {
          const Icon = providerIcons[index % providerIcons.length];
          return (
            <article className="connection" key={ai.id}>
              <div className="setting-row">
                <span className="glyph">
                  <Icon />
                </span>
                <div className="row-copy">
                  <strong>{ai.name}</strong>
                  <small>{ai.description}</small>
                </div>
                <Toggle
                  label={ai.name}
                  checked={ai.enabled}
                  disabled={disabled}
                  onChange={() => changeAi(ai.id, { enabled: !ai.enabled })}
                />
              </div>
              <ScopeChips
                name={ai.name}
                topics={ai.id === "local" ? topics : publicTopics}
                selected={ai.allowed_topics}
                disabled={disabled}
                change={(ids) => changeAi(ai.id, { allowed_topics: ids })}
              />
            </article>
          );
        })}
        {!chatProviders.length && (
          <p className="empty">Подключения ещё не настроены.</p>
        )}
      </section>
      <section>
        <h2>Источники памяти</h2>
        {settings.app_sources.map((source, i) => {
          const Icon = sourceIcons[i % sourceIcons.length];
          return (
            <div key={source.id} className="setting-row underline">
              <span className="glyph">
                <Icon />
              </span>
              <div className="row-copy">
                <strong>{source.name}</strong>
                <small>{source.description}</small>
              </div>
              <Toggle
                label={source.name}
                checked={source.enabled}
                disabled={disabled}
                onChange={() =>
                  save({
                    ...settings,
                    app_sources: settings.app_sources.map((s) =>
                      s.id === source.id ? { ...s, enabled: !s.enabled } : s,
                    ),
                  })
                }
              />
            </div>
          );
        })}
        {!settings.app_sources.length && (
          <p className="empty">Источники ещё не настроены.</p>
        )}
      </section>
      <section>
        <h2>Плагины сообщества</h2>
        <div className="plugin-strip">
          {["Папка с файлами", "Встречи Granola"].map((name, i) => (
            <button key={name} onClick={() => setPlugin(name)}>
              {i ? <Blocks size={19} /> : <FolderOpen size={19} />} {name}
              <ChevronRight size={15} />
            </button>
          ))}
        </div>
      </section>
      {plugin && (
        <Modal title={plugin} close={() => setPlugin("")}>
          <p>
            {plugin === "Встречи Granola"
              ? "Импортирует заметки со встреч из экспорта Granola. Заметки и задачи появятся в теме «Созвоны»."
              : "Импортирует текстовые файлы и Markdown из локальной папки. Каждый файл становится отдельной заметкой в теме."}
          </p>
        </Modal>
      )}
    </div>
  );
}
