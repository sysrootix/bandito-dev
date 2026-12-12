import { useEffect, useRef, useState } from "react";
import {
  AlertCircle,
  ArrowRight,
  Pencil,
  Folder,
  FolderPlus,
  Laptop,
  NotebookText,
  ShieldCheck,
  Sparkles,
} from "lucide-react";
import { backend } from "../lib/backend";
import { useI18n, type Locale } from "../lib/i18n";
import { markJourneyHarvested } from "../lib/onboardingJourney";
import { usePlatform } from "../lib/platform";
import type {
  ApprovedHarvestItem,
  HarvestCandidate,
  HarvestExtractResult,
  HarvestSourceInfo,
  HarvestProgress,
  Topic,
} from "../lib/model";
import { errorMessage, Modal, Toggle } from "./shared";
import { SelectDropdown } from "./SelectDropdown";
import { BrandIcon, type BrandId } from "./BrandIcons";
import { HarvestFilterControls, useHarvestFilters } from "./HarvestFilters";
import { RaccoonProgress } from "./RaccoonProgress";
import "./harvester.css";

const brands: Record<string, BrandId | undefined> = {
  codex: "codex",
  "claude code": "claude",
  claude: "claude",
  gemini: "gemini",
  granola: "granola",
};

function SourceIcon({ source, size }: { source: string; size: number }) {
  const id = brands[source.split(" · ")[0].toLowerCase()];
  return id ? <BrandIcon id={id} size={size} /> : <NotebookText size={size} />;
}

type ReviewItem = HarvestCandidate & { topicId: string };
type Phase = "sources" | "analyzing" | "review" | "done";
type HarvestProps = {
  topics: Topic[];
  reload: () => Promise<void>;
  report: (message: string) => void;
  close: () => void;
  onOpenChat?: () => void;
};

function suggestedTopic(
  item: HarvestCandidate,
  topics: Topic[],
  locale: Locale,
) {
  const fallbackTitle = locale === "en" ? "From chats" : "Из чатов";
  return (
    topics.find((topic) => topic.id === item.suggestedTopicId) ??
    topics.find(
      (topic) =>
        topic.title.trim().toLocaleLowerCase(locale) ===
        (item.suggestedTopicTitle.trim() || fallbackTitle).toLocaleLowerCase(
          locale,
        ),
    )
  );
}

function countLabel(
  n: number,
  locale: Locale,
  ruOne: string,
  ruFew: string,
  ruMany: string,
  enOne: string,
  enMany: string,
) {
  if (locale === "en") return `${n} ${n === 1 ? enOne : enMany}`;
  const last = n % 10;
  const teen = n % 100 >= 11 && n % 100 <= 14;
  return (
    n +
    " " +
    (!teen && last === 1
      ? ruOne
      : !teen && last >= 2 && last <= 4
        ? ruFew
        : ruMany)
  );
}

function ReviewCard({
  item,
  topics,
  update,
}: {
  item: ReviewItem;
  topics: Topic[];
  update: (patch: Partial<ReviewItem>) => void;
}) {
  const { tr, locale } = useI18n();
  const [editing, setEditing] = useState(false);
  const newTitle = item.suggestedTopicTitle;
  const options = topics.map((topic) => ({
    value: topic.id,
    label: topic.title,
    icon: <Folder size={14} />,
  }));
  if (!suggestedTopic(item, topics, locale))
    options.push({
      value: "",
      label: tr(`+ Создать тему «${newTitle}»`, `+ Create topic "${newTitle}"`),
      icon: <FolderPlus size={14} />,
    });
  const title = item.title.trim() || tr("Без заголовка", "Untitled");
  return (
    <article className="harvest-card" data-selected={item.selected}>
      <label className="harvest-card-head">
        <input
          type="checkbox"
          checked={item.selected}
          aria-label={tr(
            `Выбрать запись «${title}»`,
            `Select note "${title}"`,
          )}
          onChange={(event) => update({ selected: event.target.checked })}
        />
        <strong>{title}</strong>
        {!item.selected && <small>{tr("Пропущено", "Skipped")}</small>}
      </label>
      {item.selected && (
        <>
          {editing ? (
            <div className="harvest-fields">
              <label>
                {tr("Заголовок", "Title")}
                <input
                  value={item.title}
                  required
                  autoFocus
                  maxLength={90}
                  onChange={(e) => update({ title: e.target.value })}
                />
              </label>
              <label>
                {tr("Текст записи", "Note body")}
                <textarea
                  value={item.body}
                  required
                  rows={4}
                  onChange={(e) => update({ body: e.target.value })}
                />
              </label>
            </div>
          ) : (
            <p className="harvest-card-body selectable-text">{item.body}</p>
          )}
          <div className="harvest-card-tools">
            <small className="harvest-chip">
              <SourceIcon source={item.sourceLabel} size={12} />
              {item.sourceLabel}
            </small>
            <SelectDropdown
              label={tr(`Тема записи «${title}»`, `Topic for "${title}"`)}
              value={item.topicId}
              options={options}
              onChange={(topicId) => update({ topicId })}
            />
            <button
              type="button"
              className="harvest-edit"
              aria-expanded={editing}
              onClick={() => setEditing(!editing)}
            >
              <Pencil size={13} />
              {editing ? tr("Готово", "Done") : tr("Изменить", "Edit")}
            </button>
          </div>
        </>
      )}
    </article>
  );
}

export function MemoryHarvester({
  topics,
  reload,
  report,
  close,
  onOpenChat,
}: HarvestProps) {
  const { tr, locale } = useI18n();
  const { isMac } = usePlatform();
  const [phase, setPhase] = useState<Phase>("sources");
  const [savedSummary, setSavedSummary] = useState<{
    addedNotes: number;
    createdTopics: number;
    skippedDuplicates: number;
  } | null>(null);
  const [sources, setSources] = useState<HarvestSourceInfo[] | null>(null);
  const [sourceIds, setSourceIds] = useState<string[]>([]);
  const selection = useHarvestFilters(sourceIds, phase === "sources");
  const [progress, setProgress] = useState<HarvestProgress | null>(null);
  const [useAi, setUseAi] = useState(true);
  const [result, setResult] = useState<HarvestExtractResult | null>(null);
  const [items, setItems] = useState<ReviewItem[]>([]);
  const [error, setError] = useState("");
  const [scanAttempt, setScanAttempt] = useState(0);
  const [saving, setSaving] = useState(false);
  const applying = useRef(false);
  const analyzing = useRef(false);
  const alive = useRef(true);
  const body = useRef<HTMLDivElement>(null);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);
  useEffect(() => {
    let cancelled = false;
    backend
      .scanDeviceMemories()
      .then((found) => {
        if (cancelled) return;
        setSources(found);
        setSourceIds(
          found
            .filter((source) => source.available && source.sessionCount > 0)
            .map((source) => source.id),
        );
      })
      .catch((cause) => {
        if (!cancelled) setError(errorMessage(cause));
      });
    return () => {
      cancelled = true;
    };
  }, [scanAttempt]);
  useEffect(() => {
    body.current?.focus({ preventScroll: true });
    body.current?.scrollTo(0, 0);
  }, [phase]);

  async function extract() {
    if (selection.invalid || !selection.count?.matching || analyzing.current)
      return;
    setProgress({
      stage: "reading",
      runId: "",
      processed: 0,
      total: selection.count.matching,
      label: isMac
        ? tr(
            "Ищем выбранные файлы на этом Mac…",
            "Looking for selected files on this Mac…",
          )
        : tr(
            "Ищем выбранные файлы на этом компьютере…",
            "Looking for selected files on this computer…",
          ),
    });
    analyzing.current = true;
    setError("");
    setPhase("analyzing");
    try {
      const found = await backend.extractDeviceMemories(
        sourceIds,
        useAi,
        selection.filters,
        (next) => {
          if (alive.current) setProgress(next);
        },
      );
      if (!alive.current) return;
      setProgress(
        (last) =>
          last && {
            ...last,
            stage: "done",
            processed: found.scannedSessions,
            label: tr("Карточки готовы к проверке", "Cards ready for review"),
          },
      );
      if (!window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
        // Let the badge arrive at the end of the track before presenting the cards.
        await new Promise<void>((resolve) => window.setTimeout(resolve, 380));
        if (!alive.current) return;
      }
      setResult(found);
      setItems(
        found.candidates.map((item) => ({
          ...item,
          topicId: suggestedTopic(item, topics, locale)?.id ?? "",
          suggestedTopicTitle:
            item.suggestedTopicTitle.trim() || tr("Из чатов", "From chats"),
        })),
      );
      setPhase("review");
    } catch (cause) {
      if (!alive.current) return;
      setError(errorMessage(cause));
      setPhase("sources");
    } finally {
      analyzing.current = false;
    }
  }

  const chosen = items.filter((item) => item.selected);
  const incomplete = chosen.some(
    (item) =>
      !item.title.trim() ||
      [...item.title.trim()].length > 90 ||
      !item.body.trim(),
  );
  async function save() {
    if (!chosen.length || incomplete || applying.current) return;
    applying.current = true;
    setSaving(true);
    setError("");
    const approved: ApprovedHarvestItem[] = chosen.map((item) => ({
      title: item.title.trim(),
      body: item.body.trim(),
      topicId: item.topicId || null,
      newTopicTitle: item.topicId ? null : item.suggestedTopicTitle,
      sourceLabel: item.sourceLabel,
    }));
    try {
      const saved = await backend.applyHarvestedMemories(approved);
      let message = tr(
        `Добавлено записей: ${saved.addedNotes} · создано тем: ${saved.createdTopics}`,
        `Added notes: ${saved.addedNotes} · created topics: ${saved.createdTopics}`,
      );
      if (saved.skippedDuplicates > 0)
        message += tr(
          ` · пропущено повторов: ${saved.skippedDuplicates}`,
          ` · skipped duplicates: ${saved.skippedDuplicates}`,
        );
      try {
        await reload();
      } catch (cause) {
        message +=
          tr(". Не удалось обновить список: ", ". Failed to refresh list: ") +
          errorMessage(cause);
      }
      markJourneyHarvested(saved.addedNotes);
      report(message);
      setSavedSummary({
        addedNotes: saved.addedNotes,
        createdTopics: saved.createdTopics,
        skippedDuplicates: saved.skippedDuplicates,
      });
      setSaving(false);
      applying.current = false;
      setPhase("done");
    } catch (cause) {
      applying.current = false;
      setSaving(false);
      setError(errorMessage(cause));
    }
  }
  function updateItem(id: string, patch: Partial<ReviewItem>) {
    setItems((list) =>
      list.map((item) => (item.id === id ? { ...item, ...patch } : item)),
    );
  }
  const title =
    phase === "review"
      ? tr("Проверить записи", "Review notes")
      : isMac
        ? tr("Собрать память с Mac", "Harvest memory from Mac")
        : tr("Собрать память с компьютера", "Harvest memory from computer");
  return (
    <Modal
      title={title}
      close={() => {
        if (!applying.current) close();
      }}
    >
      <div ref={body} className="harvest-body" tabIndex={-1}>
        {phase === "sources" && (
          <>
            <h3>
              {isMac
                ? tr("Чаты на этом Mac", "Chats on this Mac")
                : tr("Чаты на этом компьютере", "Chats on this computer")}
            </h3>
            {sources ? (
              <>
                <div className="harvest-sources">
                  {sources.map((source) => (
                    <div key={source.id} className="harvest-source">
                      <span className="harvest-icon">
                        <SourceIcon source={source.id} size={20} />
                      </span>
                      <div>
                        <strong>{source.name}</strong>
                        <small>
                          {source.hint ||
                            countLabel(
                              source.sessionCount,
                              locale,
                              "чат",
                              "чата",
                              "чатов",
                              "chat",
                              "chats",
                            )}
                        </small>
                      </div>
                      <Toggle
                        label={source.name}
                        checked={sourceIds.includes(source.id)}
                        disabled={!source.available || !source.sessionCount}
                        onChange={() =>
                          setSourceIds((ids) =>
                            ids.includes(source.id)
                              ? ids.filter((id) => id !== source.id)
                              : [...ids, source.id],
                          )
                        }
                      />
                    </div>
                  ))}
                </div>
                <HarvestFilterControls state={selection} />
                {!sources.some((s) => s.available && s.sessionCount > 0) && (
                  <p className="harvest-muted">
                    {isMac
                      ? tr(
                          "Чаты пока не найдены. Начните разговор в Codex, Claude или Gemini на этом Mac.",
                          "No chats found yet. Start a conversation in Codex, Claude, or Gemini on this Mac.",
                        )
                      : tr(
                          "Чаты пока не найдены. Начните разговор в Codex, Claude или Gemini на этом компьютере.",
                          "No chats found yet. Start a conversation in Codex, Claude, or Gemini on this computer.",
                        )}
                  </p>
                )}
              </>
            ) : (
              !error && (
                <p role="status">
                  {isMac
                    ? tr(
                        "Ищем чаты на этом Mac…",
                        "Scanning for chats on this Mac…",
                      )
                    : tr(
                        "Ищем чаты на этом компьютере…",
                        "Scanning for chats on this computer…",
                      )}
                </p>
              )
            )}
            <div className="harvest-privacy">
              <div className="harvest-privacy-title">
                <ShieldCheck size={18} />
                <strong>{tr("Обработка чатов", "Chat processing")}</strong>
              </div>
              <div className="harvest-ai">
                <span>{tr("Использовать AI", "Use AI")}</span>
                <Toggle
                  label={tr("Использовать AI", "Use AI")}
                  checked={useAi}
                  onChange={() => setUseAi(!useAi)}
                />
              </div>
              <p>
                {useAi
                  ? isMac
                    ? tr(
                        "Ключи и пароли скрываются на этом Mac. Очищенные фрагменты получит Codex, Claude или Gemini для поиска проектов, фактов и задач.",
                        "Keys and passwords are redacted locally on this Mac. Sanitized snippets are sent to Codex, Claude, or Gemini to extract projects, facts, and tasks.",
                      )
                    : tr(
                        "Ключи и пароли скрываются на этом компьютере. Очищенные фрагменты получит Codex, Claude или Gemini для поиска проектов, фактов и задач.",
                        "Keys and passwords are redacted locally on this computer. Sanitized snippets are sent to Codex, Claude, or Gemini to extract projects, facts, and tasks.",
                      )
                  : isMac
                    ? tr(
                        "Всё анализируется локально на вашем Mac. Ключи и пароли автоматически скрываются.",
                        "Everything is analyzed locally on your Mac. Keys and passwords are redacted automatically.",
                      )
                    : tr(
                        "Всё анализируется локально на этом компьютере. Ключи и пароли автоматически скрываются.",
                        "Everything is analyzed locally on this computer. Keys and passwords are redacted automatically.",
                      )}
              </p>
            </div>
          </>
        )}
        {phase === "analyzing" && progress && (
          <RaccoonProgress progress={progress} />
        )}
        {phase === "review" && result && (
          <>
            <div className="harvest-summary">
              <h3>
                {tr(
                  `Найдено ${countLabel(items.length, locale, "запись", "записи", "записей", "note", "notes")} · выбрано ${chosen.length}`,
                  `Found ${countLabel(items.length, locale, "запись", "записи", "записей", "note", "notes")} · ${chosen.length} selected`,
                )}
              </h3>
              <span className="harvest-provider">
                {result.usedAi ? <Sparkles size={13} /> : <Laptop size={13} />}
                {result.usedAi
                  ? tr(
                      "Подготовлено через " + result.providerLabel,
                      "Prepared with " + result.providerLabel,
                    )
                  : tr("Собрано локально", "Harvested locally")}
              </span>
            </div>
            <p className="harvest-muted">
              {tr(
                `Чатов и заметок просмотрено: ${result.scannedSessions}.`,
                `Chats and notes scanned: ${result.scannedSessions}.`,
              )}{" "}
              {items.length
                ? tr(
                    "Выберите записи, которые хотите сохранить.",
                    "Select the notes you want to save.",
                  )
                : tr(
                    "Подходящих записей пока нет.",
                    "No relevant notes found yet.",
                  )}
            </p>
            {result.warning && (
              <div className="harvest-notice" role="status">
                <AlertCircle size={15} />
                {result.warning}
              </div>
            )}
            {items.length > 0 && (
              <fieldset className="harvest-review" disabled={saving}>
                <div className="harvest-selection">
                  <button
                    disabled={chosen.length === items.length}
                    onClick={() =>
                      setItems((list) =>
                        list.map((item) => ({ ...item, selected: true })),
                      )
                    }
                  >
                    {tr("Выбрать все", "Select all")}
                  </button>
                  <span>·</span>
                  <button
                    disabled={!chosen.length}
                    onClick={() =>
                      setItems((list) =>
                        list.map((item) => ({ ...item, selected: false })),
                      )
                    }
                  >
                    {tr("Снять все", "Deselect all")}
                  </button>
                </div>
                {items.map((item) => (
                  <ReviewCard
                    key={item.id}
                    item={item}
                    topics={topics}
                    update={(patch) => updateItem(item.id, patch)}
                  />
                ))}
              </fieldset>
            )}
          </>
        )}
        {error && (
          <div className="harvest-notice" role="alert">
            <AlertCircle size={15} />
            {error}
          </div>
        )}
        {phase === "done" && savedSummary && (
          <div className="harvest-empty" style={{ padding: "28px 16px" }}>
            <Sparkles size={28} style={{ color: "var(--accent)" }} />
            <h3 style={{ margin: "12px 0 6px", fontSize: 18 }}>
              {tr("Память пополнена!", "Memory updated!")}
            </h3>
            <p style={{ margin: "0 0 14px", color: "var(--muted)" }}>
              {tr(
                `Добавлено записей: ${savedSummary.addedNotes}${savedSummary.createdTopics ? ` · новых тем: ${savedSummary.createdTopics}` : ""}`,
                `Added notes: ${savedSummary.addedNotes}${savedSummary.createdTopics ? ` · new topics: ${savedSummary.createdTopics}` : ""}`,
              )}
            </p>
            <p style={{ margin: 0, maxWidth: 420, fontSize: 13.5, lineHeight: 1.5 }}>
              {tr(
                "Следующий шаг гида: откройте Диалог и задайте первый вопрос памяти, чтобы проверить, как нейросеть отвечает с вашим контекстом.",
                "Next guide step: open Dialog and ask your memory a question to see your AI answer with full context.",
              )}
            </p>
          </div>
        )}
        {incomplete && (
          <div className="harvest-notice" role="status">
            {tr(
              "Укажите заголовок до 90 символов и текст каждой выбранной записи.",
              "Provide a title (up to 90 characters) and body for each selected note.",
            )}
          </div>
        )}
      </div>
      <footer className="harvest-footer">
        {phase === "done" ? (
          <>
            <button className="harvest-cancel" onClick={close}>
              {tr("К обзору и гиду", "Back to overview")}
            </button>
            <button
              className="primary"
              onClick={() => {
                close();
                if (onOpenChat) {
                  onOpenChat();
                } else if (typeof window !== "undefined") {
                  window.dispatchEvent(new Event("bandito:open-chat"));
                }
              }}
            >
              {tr("Дальше: спросить у памяти", "Next: ask your memory")}{" "}
              <ArrowRight size={15} />
            </button>
          </>
        ) : (
          <button className="harvest-cancel" disabled={saving} onClick={close}>
            {tr("Отмена", "Cancel")}
          </button>
        )}
        {phase === "sources" &&
          (sources === null && error ? (
            <button
              className="primary"
              onClick={() => {
                setError("");
                setScanAttempt((n) => n + 1);
              }}
            >
              {tr("Повторить поиск чатов", "Scan chats again")}
            </button>
          ) : (
            <button
              className="primary"
              disabled={!!selection.invalid || !selection.count?.matching}
              onClick={() => void extract()}
            >
              {tr("Найти важное в чатах", "Find highlights in chats")}{" "}
              <ArrowRight size={15} />
            </button>
          ))}
        {phase === "review" && (
          <button
            className="primary"
            disabled={!chosen.length || incomplete || saving}
            onClick={() => void save()}
          >
            {saving
              ? tr("Сохраняем…", "Saving…")
              : tr(
                  `Добавить в память (${chosen.length})`,
                  `Add to memory (${chosen.length})`,
                )}
          </button>
        )}
      </footer>
    </Modal>
  );
}
