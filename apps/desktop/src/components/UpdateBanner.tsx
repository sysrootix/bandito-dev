import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  AlertCircle,
  ArrowDownToLine,
  ExternalLink,
  RotateCw,
  Sparkles,
  X,
} from "lucide-react";
import { APP_NAME, APP_VERSION } from "../config/brand";
import { backend, isDesktop } from "../lib/backend";
import { formatLocaleTag, useI18n, type Locale } from "../lib/i18n";
import {
  startUpdatePolling,
  useUpdater,
  type UpdateInstallProgress,
} from "../lib/updater";
import { MarkdownView } from "./MarkdownView";
import { Modal } from "./shared";
import "./update-banner.css";

function formatReleaseDate(iso: string | null, locale: Locale): string | null {
  if (!iso) return null;
  const parsed = new Date(iso);
  if (!Number.isFinite(parsed.getTime())) return null;
  return parsed.toLocaleDateString(formatLocaleTag(locale), {
    day: "numeric",
    month: "long",
    year: "numeric",
  });
}

function formatInstallStage(
  progress: UpdateInstallProgress,
  tr: (ru: string, en: string) => string,
): string {
  if (progress.stage === "downloading") {
    const pct = Math.max(0, Math.min(100, Math.round(progress.percent)));
    return tr(`Скачиваем… ${pct}%`, `Downloading… ${pct}%`);
  }
  if (progress.stage === "installing") {
    return tr("Устанавливаем…", "Installing…");
  }
  return tr("Перезапуск…", "Restarting…");
}

function formatInstallError(
  cause: unknown,
  locale: Locale,
  tr: (ru: string, en: string) => string,
): string {
  const raw =
    typeof cause === "string"
      ? cause
      : cause instanceof Error
        ? cause.message
        : "";
  const trimmed = raw.trim();
  if (!trimmed) {
    return tr(
      "Не удалось установить обновление. Попробуйте ещё раз.",
      "Failed to install the update. Please try again.",
    );
  }
  if (locale === "en" && /[А-Яа-яЁё]/.test(trimmed)) {
    return "Failed to install the update. Please check your connection and try again.";
  }
  return trimmed;
}

export function UpdateBanner() {
  const { tr, locale } = useI18n();
  const { release, dismissed, dismiss } = useUpdater(APP_VERSION);
  const [changelogOpen, setChangelogOpen] = useState(false);
  const [downloadStarted, setDownloadStarted] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [installProgress, setInstallProgress] =
    useState<UpdateInstallProgress | null>(null);
  const [installError, setInstallError] = useState("");

  useEffect(() => startUpdatePolling(APP_VERSION), []);

  useEffect(() => {
    const openChangelog = () => setChangelogOpen(true);
    window.addEventListener("bandito-open-changelog", openChangelog);
    return () =>
      window.removeEventListener("bandito-open-changelog", openChangelog);
  }, []);

  useEffect(() => {
    if (!isDesktop) return;
    let active = true;
    let unlisten: (() => void) | null = null;
    void listen<UpdateInstallProgress>("app-update-progress", ({ payload }) => {
      if (!active) return;
      setInstallProgress(payload);
    }).then((stop) => {
      if (active) {
        unlisten = stop;
      } else {
        stop();
      }
    });
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  if (!release) return null;

  async function openExternal(url: string) {
    try {
      await backend.openExternalUrl(url);
    } catch {
      window.open(url, "_blank", "noopener,noreferrer");
    }
  }

  async function startUpdate(url: string) {
    if (installing) return;
    if (!isDesktop) {
      setDownloadStarted(true);
      await openExternal(url);
      return;
    }

    setInstalling(true);
    setInstallError("");
    setInstallProgress({ stage: "downloading", percent: 0 });
    try {
      await backend.installAppUpdate(url);
    } catch (cause) {
      setInstalling(false);
      setInstallProgress(null);
      setInstallError(formatInstallError(cause, locale, tr));
    }
  }

  const publishedLabel = formatReleaseDate(release.publishedAt, locale);
  const stageLabel = installProgress
    ? formatInstallStage(installProgress, tr)
    : tr("Обновляем…", "Updating…");
  const progressPercent = installProgress
    ? Math.max(0, Math.min(100, Math.round(installProgress.percent)))
    : 0;
  const isFinalizing =
    installProgress?.stage === "installing" ||
    installProgress?.stage === "restarting";

  return (
    <>
      {!dismissed && (
        <section
          className="update-banner"
          aria-label={tr(
            `Доступно обновление ${APP_NAME} v${release.version}`,
            `Update available: ${APP_NAME} v${release.version}`,
          )}
        >
          <div className="update-banner-head">
            <span className="update-banner-badge" aria-hidden="true">
              <Sparkles size={13} />
            </span>
            <strong className="update-banner-title">
              {tr(`Доступно v${release.version}`, `v${release.version} available`)}
            </strong>
            {!installing && (
              <button
                type="button"
                className="update-banner-close"
                aria-label={tr(
                  "Скрыть уведомление об обновлении",
                  "Dismiss update notification",
                )}
                title={tr("Скрыть", "Dismiss")}
                onClick={dismiss}
              >
                <X size={13} />
              </button>
            )}
          </div>

          {installing && (
            <div className="update-progress" role="status" aria-live="polite">
              <div className="update-progress-row">
                <span className="update-progress-label">{stageLabel}</span>
              </div>
              <div
                className="update-progress-track"
                role="progressbar"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={progressPercent}
              >
                <div
                  className={`update-progress-fill${isFinalizing ? " is-finalizing" : ""}`}
                  style={{ width: `${progressPercent}%` }}
                />
              </div>
            </div>
          )}

          {!installing && installError && (
            <p className="update-banner-error" role="alert">
              <AlertCircle size={13} aria-hidden="true" />
              <span>{installError}</span>
            </p>
          )}

          {!isDesktop && downloadStarted && (
            <p className="update-banner-hint" role="status">
              {tr(
                `Загрузка открыта. Откройте .dmg и перетащите ${APP_NAME} в «Программы».`,
                `Download started. Open the .dmg and drag ${APP_NAME} to Applications.`,
              )}
            </p>
          )}

          {!installing && (
            <div className="update-banner-actions">
              <button
                type="button"
                className="update-banner-primary"
                onClick={() => void startUpdate(release.downloadUrl)}
              >
                {installError ? (
                  <RotateCw size={13} />
                ) : (
                  <ArrowDownToLine size={13} />
                )}
                {installError
                  ? tr("Повторить", "Retry")
                  : tr("Обновить", "Update")}
              </button>
              <button
                type="button"
                className="update-banner-secondary"
                onClick={() => setChangelogOpen(true)}
              >
                {tr("Что нового", "What's new")}
              </button>
            </div>
          )}
        </section>
      )}

      {changelogOpen && (
        <Modal
          title={release.title || `${APP_NAME} v${release.version}`}
          close={() => setChangelogOpen(false)}
        >
          <div className="update-changelog">
            <div className="update-changelog-meta">
              <span className="update-changelog-tag">{release.tagName}</span>
              {publishedLabel && (
                <time dateTime={release.publishedAt ?? undefined}>
                  {publishedLabel}
                </time>
              )}
              <span className="update-changelog-current">
                {tr(`Текущая: v${APP_VERSION}`, `Current: v${APP_VERSION}`)}
              </span>
            </div>
            <div className="update-changelog-body selectable-text">
              <MarkdownView
                markdown={
                  release.body ||
                  tr(
                    "Исправления ошибок, улучшения производительности и стабильности.",
                    "Bug fixes, performance improvements, and stability updates.",
                  )
                }
              />
            </div>

            {installing ? (
              <div
                className="update-progress update-progress--modal"
                role="status"
                aria-live="polite"
              >
                <div className="update-progress-row">
                  <span className="update-progress-label">{stageLabel}</span>
                </div>
                <div
                  className="update-progress-track"
                  role="progressbar"
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-valuenow={progressPercent}
                >
                  <div
                    className={`update-progress-fill${isFinalizing ? " is-finalizing" : ""}`}
                    style={{ width: `${progressPercent}%` }}
                  />
                </div>
              </div>
            ) : installError ? (
              <p
                className="update-banner-error update-banner-error--modal"
                role="alert"
              >
                <AlertCircle size={14} aria-hidden="true" />
                <span>{installError}</span>
              </p>
            ) : (
              <p className="update-changelog-guide">
                {isDesktop ? (
                  tr(
                    `${APP_NAME} сам скачает обновление, установит его и перезапустится.`,
                    `${APP_NAME} will download, install the update, and relaunch automatically.`,
                  )
                ) : locale === "en" ? (
                  <>
                    After downloading, open{" "}
                    <code>{release.assetName || ".dmg"}</code>, drag {APP_NAME}{" "}
                    into Applications to replace the existing app, and relaunch.
                  </>
                ) : (
                  <>
                    После скачивания откройте{" "}
                    <code>{release.assetName || ".dmg"}</code>, перетащите{" "}
                    {APP_NAME} в папку «Программы» с заменой и перезапустите
                    приложение.
                  </>
                )}
              </p>
            )}

            <footer className="update-changelog-footer">
              <button
                type="button"
                className="update-changelog-link"
                onClick={() => void openExternal(release.htmlUrl)}
              >
                <ExternalLink size={14} />
                {tr("Открыть на GitHub", "Open on GitHub")}
              </button>
              <button
                type="button"
                className="update-changelog-cta"
                disabled={installing}
                onClick={() => void startUpdate(release.downloadUrl)}
              >
                {installError ? (
                  <RotateCw size={15} />
                ) : (
                  <ArrowDownToLine size={15} />
                )}
                {installing
                  ? stageLabel
                  : installError
                    ? tr("Повторить", "Retry")
                    : isDesktop
                      ? tr("Обновить", "Update")
                      : tr("Скачать обновление", "Download update")}
              </button>
            </footer>
          </div>
        </Modal>
      )}
    </>
  );
}
