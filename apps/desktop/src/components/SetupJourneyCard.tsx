import { useState } from "react";
import {
  ArrowRight,
  Check,
  ChevronDown,
  ChevronUp,
  Sparkles,
  X,
} from "lucide-react";
import { useI18n } from "../lib/i18n";
import { usePlatform } from "../lib/platform";
import {
  dismissJourney,
  type JourneyStepId,
  type JourneySummary,
} from "../lib/onboardingJourney";
import "./setup-journey.css";

export interface JourneyActions {
  onConnectAi: () => void;
  onHarvestMemory: () => void;
  onAskFirstQuestion: (prompt?: string) => void;
  onConnectWorkspace: () => void;
  onEnableBackup: () => void;
}

export function SetupJourneyCard({
  summary,
  actions,
  compact = false,
  allowDismiss = true,
  onAfterAction,
}: {
  summary: JourneySummary;
  actions: JourneyActions;
  compact?: boolean;
  allowDismiss?: boolean;
  onAfterAction?: () => void;
}) {
  const { tr } = useI18n();
  const { isMac, supportsBiometrics, supportsAppleCalendar } = usePlatform();
  const [expanded, setExpanded] = useState(!compact);

  const samplePrompt = tr(
    "Что важного было на этой неделе?",
    "What was important this week?",
  );

  function trigger(id: JourneyStepId) {
    if (id === "connect-ai") actions.onConnectAi();
    else if (id === "harvest-memory") actions.onHarvestMemory();
    else if (id === "first-question") actions.onAskFirstQuestion(samplePrompt);
    else if (id === "connect-workspace") actions.onConnectWorkspace();
    else if (id === "enable-backup") actions.onEnableBackup();
    onAfterAction?.();
  }

  function stepCopy(id: JourneyStepId, detectedAgents?: string[]) {
    if (id === "connect-ai") {
      const detected =
        detectedAgents && detectedAgents.length > 0
          ? isMac
            ? tr(
                `Найдены на этом Mac: ${detectedAgents.slice(0, 4).join(", ")}`,
                `Detected on this Mac: ${detectedAgents.slice(0, 4).join(", ")}`,
              )
            : tr(
                `Найдены на этом компьютере: ${detectedAgents.slice(0, 4).join(", ")}`,
                `Detected on this computer: ${detectedAgents.slice(0, 4).join(", ")}`,
              )
          : tr(
              "Подключите Claude, Codex, Cursor, Windsurf, Antigravity или Gemini в 1 клик через MCP.",
              "Connect Claude, Codex, Cursor, Windsurf, Antigravity, or Gemini in 1 click via MCP.",
            );
      return {
        title: tr("Подключите первую нейросеть", "Connect your first AI agent"),
        desc: detected,
        cta: tr("Подключить в Связях", "Open Connections"),
      };
    }
    if (id === "harvest-memory") {
      return {
        title: isMac
          ? tr("Соберите память из чатов", "Harvest memory from your Mac")
          : tr(
              "Соберите память из чатов",
              "Harvest memory from this computer",
            ),
        desc: tr(
          "Bandito соберёт важные факты из прошлых чатов AI и встреч Granola в чистые заметки.",
          "Bandito distills key facts from your past AI chats and Granola meetings into clean notes.",
        ),
        cta: isMac
          ? tr("Собрать память с Mac", "Harvest from Mac")
          : tr("Собрать память с компьютера", "Harvest from computer"),
      };
    }
    if (id === "first-question") {
      return {
        title: tr("Задайте первый вопрос памяти", "Ask your memory anything"),
        desc: tr(
          "Проверьте, как нейросеть отвечает с учётом ваших проектов, заметок и встреч.",
          "See how your AI answers with full context of your projects, notes, and meetings.",
        ),
        cta: tr("Открыть Диалог", "Try Memory Chat"),
      };
    }
    if (id === "connect-workspace") {
      return {
        title: tr(
          "Подключите Почту, Календарь или Пароли",
          "Connect Mail, Calendar, or Passwords",
        ),
        desc:
          supportsBiometrics && supportsAppleCalendar
            ? tr(
                "Все письма, встречи и Touch ID сейф паролей в одном локальном окне.",
                "Unified inbox, Apple & Google Calendar, and Touch ID encrypted vault in one workspace.",
              )
            : tr(
                "Все письма, встречи и зашифрованный сейф паролей в одном локальном окне.",
                "Unified inbox, Google Calendar, and encrypted password vault in one workspace.",
              ),
        cta: tr("Подключить сервисы", "Connect workspace"),
      };
    }
    return {
      title: tr("Включите резервную копию", "Set up a personal backup"),
      desc: isMac
        ? tr(
            "Даже если Mac сломается — вся память останется у вас в читаемых Markdown-файлах на GitHub или VPS.",
            "Keep a readable Markdown mirror of your memory on your own private GitHub or VPS.",
          )
        : tr(
            "Даже если компьютер сломается — вся память останется у вас в читаемых Markdown-файлах на GitHub или VPS.",
            "Keep a readable Markdown mirror of your memory on your own private GitHub or VPS.",
          ),
      cta: tr("Настроить копии", "Configure backups"),
    };
  }

  if (summary.allDone) {
    return (
      <section className="sj-card sj-complete" aria-label={tr("Настройка завершена", "Setup complete")}>
        <div className="sj-head">
          <div className="sj-title-wrap">
            <span className="sj-badge-ok" aria-hidden="true">
              <Check size={14} />
            </span>
            <div>
              <h3>{tr("Bandito полностью настроен!", "Bandito is all set!")}</h3>
              <p className="sj-sub">
                {tr(
                  "Все 5 шагов пройдены. Память обновляется и синхронизируется автоматически.",
                  "All 5 steps complete. Your memory now updates and syncs automatically.",
                )}
              </p>
            </div>
          </div>
          {allowDismiss && (
            <button
              type="button"
              className="sj-icon-btn"
              aria-label={tr("Скрыть", "Dismiss")}
              onClick={() => dismissJourney()}
            >
              <X size={15} />
            </button>
          )}
        </div>
      </section>
    );
  }

  const active = summary.activeStep;

  return (
    <section
      className={"sj-card" + (compact ? " is-compact" : "")}
      aria-label={tr("Первые шаги в Bandito", "Getting started with Bandito")}
    >
      <div className="sj-head">
        <div className="sj-title-wrap">
          <span className="sj-badge" aria-hidden="true">
            <Sparkles size={14} />
          </span>
          <div>
            <h3>{tr("Первые шаги в Bandito", "Getting started with Bandito")}</h3>
            <p className="sj-sub">
              {tr(
                `Выполнено ${summary.completedCount} из ${summary.totalCount} · ${summary.percent}%`,
                `${summary.completedCount} of ${summary.totalCount} complete · ${summary.percent}%`,
              )}
            </p>
          </div>
        </div>
        <div className="sj-head-actions">
          {compact && (
            <button
              type="button"
              className="sj-toggle-btn"
              onClick={() => setExpanded((v) => !v)}
            >
              {expanded
                ? tr("Свернуть", "Collapse")
                : tr("Все шаги", "All steps")}
              {expanded ? <ChevronUp size={14} /> : <ChevronDown size={14} />}
            </button>
          )}
          {allowDismiss && (
            <button
              type="button"
              className="sj-icon-btn"
              aria-label={tr("Скрыть подсказки", "Hide guide")}
              title={tr("Скрыть (всегда можно открыть в Гиде слева)", "Hide (always available in Guide)")}
              onClick={() => dismissJourney()}
            >
              <X size={15} />
            </button>
          )}
        </div>
      </div>

      <div className="sj-progress" role="progressbar" aria-valuenow={summary.percent} aria-valuemin={0} aria-valuemax={100}>
        <div className="sj-progress-fill" style={{ width: `${summary.percent}%` }} />
      </div>

      {!expanded && active && (() => {
        const copy = stepCopy(active.id, active.detectedAgents);
        return (
          <div className="sj-active-row">
            <div className="sj-active-copy">
              <span className="sj-step-num">
                {tr(`Шаг ${active.order}`, `Step ${active.order}`)}
              </span>
              <strong>{copy.title}</strong>
              <p>{copy.desc}</p>
            </div>
            <button
              type="button"
              className="sj-cta"
              onClick={() => trigger(active.id)}
            >
              {copy.cta}
              <ArrowRight size={14} />
            </button>
          </div>
        );
      })()}

      {expanded && (
        <ol className="sj-list">
          {summary.steps.map((step) => {
            const copy = stepCopy(step.id, step.detectedAgents);
            const isActive = active?.id === step.id;
            return (
              <li
                key={step.id}
                className={
                  "sj-item" +
                  (step.done ? " is-done" : "") +
                  (isActive ? " is-active" : "")
                }
              >
                <span className="sj-check" aria-hidden="true">
                  {step.done ? <Check size={13} /> : step.order}
                </span>
                <div className="sj-item-copy">
                  <strong>{copy.title}</strong>
                  <p>{copy.desc}</p>
                </div>
                {!step.done && (
                  <button
                    type="button"
                    className={isActive ? "sj-cta" : "sj-secondary"}
                    onClick={() => trigger(step.id)}
                  >
                    {copy.cta}
                    <ArrowRight size={13} />
                  </button>
                )}
              </li>
            );
          })}
        </ol>
      )}
    </section>
  );
}
