import { useRef, useState, type FormEvent } from "react";
import { Bug, CheckCircle2, Lightbulb, Send } from "lucide-react";
import { APP_NAME, APP_VERSION } from "../config/brand";
import { backend } from "../lib/backend";
import { tr as translatePair, useI18n, type Locale } from "../lib/i18n";
import { Modal } from "./shared";

type FeedbackKind = "bug" | "idea";

function detectOsLabel(): string {
  if (typeof navigator === "undefined") return "macOS";
  const ua = `${navigator.platform ?? ""} ${navigator.userAgent ?? ""}`;
  if (/mac/i.test(ua)) return "macOS";
  if (/win/i.test(ua)) return "Windows";
  if (/linux/i.test(ua)) return "Linux";
  return "Desktop";
}

function friendlyFeedbackError(cause: unknown, locale: Locale): string {
  const raw =
    typeof cause === "string"
      ? cause
      : cause instanceof Error
        ? cause.message
        : "";
  const trimmed = raw.trim();
  if (!trimmed || /load failed|failed to fetch|networkerror/i.test(trimmed)) {
    return translatePair(
      "Не удалось отправить сообщение. Проверьте подключение к сети.",
      "Couldn't send feedback. Check your internet connection.",
      locale,
    );
  }
  return trimmed;
}

export function FeedbackModal({ onClose }: { onClose: () => void }) {
  const { tr, locale } = useI18n();
  const titleRef = useRef<HTMLInputElement>(null);
  const [kind, setKind] = useState<FeedbackKind>("bug");
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState("");
  const [submitted, setSubmitted] = useState(false);

  const osLabel = detectOsLabel();

  async function handleSubmit(event?: FormEvent) {
    event?.preventDefault();
    if (submitting) return;

    const cleanTitle = title.trim();
    const cleanBody = body.trim();
    if (!cleanTitle) {
      setError(tr("Укажите короткий заголовок.", "Enter a short title."));
      titleRef.current?.focus();
      return;
    }
    if (!cleanBody) {
      setError(
        tr(
          "Опишите подробнее проблему или идею.",
          "Describe the issue or idea in more detail.",
        ),
      );
      return;
    }

    setSubmitting(true);
    setError("");
    try {
      await backend.submitFeedback({
        kind,
        title: cleanTitle,
        body: cleanBody,
        appVersion: APP_VERSION,
      });
      setSubmitted(true);
    } catch (cause) {
      setError(friendlyFeedbackError(cause, locale));
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <Modal
      title={tr("Написать разработчику", "Send feedback")}
      close={onClose}
      initialFocus={submitted ? undefined : titleRef}
    >
      {submitted ? (
        <div className="feedback-success">
          <span className="feedback-success-icon" aria-hidden="true">
            <CheckCircle2 size={28} strokeWidth={1.8} />
          </span>
          <h3>
            {tr(
              "Спасибо! Сообщение отправлено разработчику",
              "Thanks! Your feedback has been sent",
            )}
          </h3>
          <p>
            {tr(
              `Мы получили ваше обращение и приложили версию ${APP_NAME} v${APP_VERSION}.`,
              `We received your message and included ${APP_NAME} v${APP_VERSION}.`,
            )}
          </p>
          <div className="feedback-success-actions">
            <button
              type="button"
              className="feedback-submit-btn"
              onClick={onClose}
            >
              {tr("Закрыть", "Close")}
            </button>
          </div>
        </div>
      ) : (
        <form
          className="feedback-form"
          onSubmit={(event) => void handleSubmit(event)}
          noValidate
        >
          <div
            className="feedback-segmented"
            role="radiogroup"
            aria-label={tr("Тип обращения", "Feedback type")}
          >
            <button
              type="button"
              role="radio"
              aria-checked={kind === "bug"}
              className={
                "feedback-segment" + (kind === "bug" ? " active" : "")
              }
              onClick={() => setKind("bug")}
            >
              <Bug size={14} strokeWidth={1.8} />
              <span>{tr("Ошибка", "Bug")}</span>
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={kind === "idea"}
              className={
                "feedback-segment" + (kind === "idea" ? " active" : "")
              }
              onClick={() => setKind("idea")}
            >
              <Lightbulb size={14} strokeWidth={1.8} />
              <span>{tr("Идея", "Idea")}</span>
            </button>
          </div>

          <label className="feedback-field">
            <span>{tr("Заголовок", "Title")}</span>
            <input
              ref={titleRef}
              type="text"
              maxLength={200}
              value={title}
              disabled={submitting}
              placeholder={
                kind === "bug"
                  ? tr(
                      "Например: не открывается вкладка при нажатии",
                      "e.g. Tab doesn't open on click",
                    )
                  : tr(
                      "Например: быстрый экспорт заметок в Markdown",
                      "e.g. Quick export of notes to Markdown",
                    )
              }
              onChange={(event) => {
                setTitle(event.target.value);
                if (error) setError("");
              }}
            />
          </label>

          <label className="feedback-field">
            <span>{tr("Описание", "Description")}</span>
            <textarea
              rows={5}
              maxLength={5000}
              value={body}
              disabled={submitting}
              placeholder={
                kind === "bug"
                  ? tr(
                      "Что вы делали, что ожидали увидеть и что произошло?",
                      "What did you do, what did you expect, and what happened?",
                    )
                  : tr(
                      "Расскажите, как эта функция поможет в ежедневной работе.",
                      "Tell us how this feature would help your daily workflow.",
                    )
              }
              onChange={(event) => {
                setBody(event.target.value);
                if (error) setError("");
              }}
              onKeyDown={(event) => {
                if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
                  event.preventDefault();
                  void handleSubmit();
                }
              }}
            />
          </label>

          <div className="feedback-meta-row">
            <span className="feedback-meta-pill">
              {APP_NAME} v{APP_VERSION} · {osLabel}
            </span>
          </div>

          {error && (
            <p className="feedback-error" role="alert">
              {error}
            </p>
          )}

          <footer className="feedback-footer">
            <button
              type="button"
              className="feedback-cancel-btn"
              disabled={submitting}
              onClick={onClose}
            >
              {tr("Отмена", "Cancel")}
            </button>
            <button
              type="submit"
              className="feedback-submit-btn"
              disabled={submitting}
            >
              <Send size={13} strokeWidth={1.9} />
              <span>
                {submitting
                  ? tr("Отправляем…", "Sending…")
                  : tr("Отправить", "Send")}
              </span>
            </button>
          </footer>
        </form>
      )}
    </Modal>
  );
}
