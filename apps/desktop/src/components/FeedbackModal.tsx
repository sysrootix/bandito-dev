import { useRef, useState, type FormEvent } from "react";
import { Bug, CheckCircle2, Lightbulb, Send } from "lucide-react";
import { APP_NAME, APP_VERSION } from "../config/brand";
import { backend } from "../lib/backend";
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

function friendlyFeedbackError(cause: unknown): string {
  const raw =
    typeof cause === "string"
      ? cause
      : cause instanceof Error
        ? cause.message
        : "";
  const trimmed = raw.trim();
  if (!trimmed || /load failed|failed to fetch|networkerror/i.test(trimmed)) {
    return "Не удалось отправить сообщение. Проверьте подключение к сети.";
  }
  return trimmed;
}

export function FeedbackModal({ onClose }: { onClose: () => void }) {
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
      setError("Укажите короткий заголовок.");
      titleRef.current?.focus();
      return;
    }
    if (!cleanBody) {
      setError("Опишите подробнее проблему или идею.");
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
      setError(friendlyFeedbackError(cause));
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <Modal
      title="Написать разработчику"
      close={onClose}
      initialFocus={submitted ? undefined : titleRef}
    >
      {submitted ? (
        <div className="feedback-success">
          <span className="feedback-success-icon" aria-hidden="true">
            <CheckCircle2 size={28} strokeWidth={1.8} />
          </span>
          <h3>Спасибо! Сообщение отправлено разработчику</h3>
          <p>
            Мы получили ваше обращение и приложили версию {APP_NAME} v
            {APP_VERSION}.
          </p>
          <div className="feedback-success-actions">
            <button
              type="button"
              className="feedback-submit-btn"
              onClick={onClose}
            >
              Закрыть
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
            aria-label="Тип обращения"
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
              <span>Ошибка</span>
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
              <span>Идея</span>
            </button>
          </div>

          <label className="feedback-field">
            <span>Заголовок</span>
            <input
              ref={titleRef}
              type="text"
              maxLength={200}
              value={title}
              disabled={submitting}
              placeholder={
                kind === "bug"
                  ? "Например: не открывается вкладка при нажатии"
                  : "Например: быстрый экспорт заметок в Markdown"
              }
              onChange={(event) => {
                setTitle(event.target.value);
                if (error) setError("");
              }}
            />
          </label>

          <label className="feedback-field">
            <span>Описание</span>
            <textarea
              rows={5}
              maxLength={5000}
              value={body}
              disabled={submitting}
              placeholder={
                kind === "bug"
                  ? "Что вы делали, что ожидали увидеть и что произошло?"
                  : "Расскажите, как эта функция поможет в ежедневной работе."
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
              Отмена
            </button>
            <button
              type="submit"
              className="feedback-submit-btn"
              disabled={submitting}
            >
              <Send size={13} strokeWidth={1.9} />
              <span>{submitting ? "Отправляем…" : "Отправить"}</span>
            </button>
          </footer>
        </form>
      )}
    </Modal>
  );
}
