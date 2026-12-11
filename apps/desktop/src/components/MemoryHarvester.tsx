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
type Phase = "sources" | "analyzing" | "review";
type HarvestProps = {
  topics: Topic[];
  reload: () => Promise<void>;
  report: (message: string) => void;
  close: () => void;
};

function suggestedTopic(item: HarvestCandidate, topics: Topic[]) {
  return (
    topics.find((topic) => topic.id === item.suggestedTopicId) ??
    topics.find(
      (topic) =>
        topic.title.trim().toLocaleLowerCase("ru") ===
        (item.suggestedTopicTitle.trim() || "Из чатов").toLocaleLowerCase("ru"),
    )
  );
}

function countLabel(n: number, one: string, few: string, many: string) {
  const last = n % 10;
  const teen = n % 100 >= 11 && n % 100 <= 14;
  return (
    n +
    " " +
    (!teen && last === 1 ? one : !teen && last >= 2 && last <= 4 ? few : many)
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
  const [editing, setEditing] = useState(false);
  const newTitle = item.suggestedTopicTitle;
  const options = topics.map((topic) => ({
    value: topic.id,
    label: topic.title,
    icon: <Folder size={14} />,
  }));
  if (!suggestedTopic(item, topics))
    options.push({
      value: "",
      label: "+ Создать тему «" + newTitle + "»",
      icon: <FolderPlus size={14} />,
    });
  const title = item.title.trim() || "Без заголовка";
  return (
    <article className="harvest-card" data-selected={item.selected}>
      <label className="harvest-card-head">
        <input
          type="checkbox"
          checked={item.selected}
          aria-label={"Выбрать запись «" + title + "»"}
          onChange={(event) => update({ selected: event.target.checked })}
        />
        <strong>{title}</strong>
        {!item.selected && <small>Пропущено</small>}
      </label>
      {item.selected && (
        <>
          {editing ? (
            <div className="harvest-fields">
              <label>
                Заголовок
                <input
                  value={item.title}
                  required
                  autoFocus
                  maxLength={90}
                  onChange={(e) => update({ title: e.target.value })}
                />
              </label>
              <label>
                Текст записи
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
              label={"Тема записи «" + title + "»"}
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
              {editing ? "Готово" : "Изменить"}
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
}: HarvestProps) {
  const [phase, setPhase] = useState<Phase>("sources");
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
      label: "Ищем выбранные файлы на этом Mac…",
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
            label: "Карточки готовы к проверке",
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
          topicId: suggestedTopic(item, topics)?.id ?? "",
          suggestedTopicTitle: item.suggestedTopicTitle.trim() || "Из чатов",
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
      let message =
        "Добавлено записей: " +
        saved.addedNotes +
        " · создано тем: " +
        saved.createdTopics;
      if (saved.skippedDuplicates > 0)
        message += " · пропущено повторов: " + saved.skippedDuplicates;
      try {
        await reload();
      } catch (cause) {
        message += ". Не удалось обновить список: " + errorMessage(cause);
      }
      close();
      report(message);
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
    phase === "review" ? "Проверить записи" : "Собрать память с Mac";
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
            <h3>Чаты на этом Mac</h3>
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
                              "чат",
                              "чата",
                              "чатов",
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
                    Чаты пока не найдены. Начните разговор в Codex, Claude или Gemini на
                    этом Mac.
                  </p>
                )}
              </>
            ) : (
              !error && <p role="status">Ищем чаты на этом Mac…</p>
            )}
            <div className="harvest-privacy">
              <div className="harvest-privacy-title">
                <ShieldCheck size={18} />
                <strong>Обработка чатов</strong>
              </div>
              <div className="harvest-ai">
                <span>Использовать AI</span>
                <Toggle
                  label="Использовать AI"
                  checked={useAi}
                  onChange={() => setUseAi(!useAi)}
                />
              </div>
              <p>
                {useAi
                  ? "Ключи и пароли скрываются на этом Mac. Очищенные фрагменты получит Codex, Claude или Gemini для поиска проектов, фактов и задач."
                  : "Всё анализируется локально на вашем Mac. Ключи и пароли автоматически скрываются."}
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
                Найдено{" "}
                {countLabel(items.length, "запись", "записи", "записей")} ·
                выбрано {chosen.length}
              </h3>
              <span className="harvest-provider">
                {result.usedAi ? <Sparkles size={13} /> : <Laptop size={13} />}
                {result.usedAi
                  ? "Подготовлено через " + result.providerLabel
                  : "Собрано локально"}
              </span>
            </div>
            <p className="harvest-muted">
              Чатов и заметок просмотрено: {result.scannedSessions}.{" "}
              {items.length
                ? "Выберите записи, которые хотите сохранить."
                : "Подходящих записей пока нет."}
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
                    Выбрать все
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
                    Снять все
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
        {incomplete && (
          <div className="harvest-notice" role="status">
            Укажите заголовок до 90 символов и текст каждой выбранной записи.
          </div>
        )}
      </div>
      <footer className="harvest-footer">
        <button className="harvest-cancel" disabled={saving} onClick={close}>
          Отмена
        </button>
        {phase === "sources" &&
          (sources === null && error ? (
            <button
              className="primary"
              onClick={() => {
                setError("");
                setScanAttempt((n) => n + 1);
              }}
            >
              Повторить поиск чатов
            </button>
          ) : (
            <button
              className="primary"
              disabled={!!selection.invalid || !selection.count?.matching}
              onClick={() => void extract()}
            >
              Найти важное в чатах <ArrowRight size={15} />
            </button>
          ))}
        {phase === "review" && (
          <button
            className="primary"
            disabled={!chosen.length || incomplete || saving}
            onClick={() => void save()}
          >
            {saving
              ? "Сохраняем…"
              : "Добавить в память (" + chosen.length + ")"}
          </button>
        )}
      </footer>
    </Modal>
  );
}
