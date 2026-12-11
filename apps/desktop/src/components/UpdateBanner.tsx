import { useEffect, useState } from "react";
import {
  ArrowDownToLine,
  ExternalLink,
  Sparkles,
  X,
} from "lucide-react";
import { APP_NAME, APP_VERSION } from "../config/brand";
import { backend } from "../lib/backend";
import {
  startUpdatePolling,
  useUpdater,
} from "../lib/updater";
import { MarkdownView } from "./MarkdownView";
import { Modal } from "./shared";
import "./update-banner.css";

function formatReleaseDate(iso: string | null): string | null {
  if (!iso) return null;
  const parsed = new Date(iso);
  if (!Number.isFinite(parsed.getTime())) return null;
  return parsed.toLocaleDateString("ru", {
    day: "numeric",
    month: "long",
    year: "numeric",
  });
}

export function UpdateBanner() {
  const { release, dismissed, dismiss } = useUpdater(APP_VERSION);
  const [changelogOpen, setChangelogOpen] = useState(false);
  const [downloadStarted, setDownloadStarted] = useState(false);

  useEffect(() => startUpdatePolling(APP_VERSION), []);

  useEffect(() => {
    const openChangelog = () => setChangelogOpen(true);
    window.addEventListener("bandito-open-changelog", openChangelog);
    return () =>
      window.removeEventListener("bandito-open-changelog", openChangelog);
  }, []);

  if (!release) return null;

  async function startDownload(url: string) {
    setDownloadStarted(true);
    try {
      await backend.openExternalUrl(url);
    } catch {
      window.open(url, "_blank", "noopener,noreferrer");
    }
  }

  const publishedLabel = formatReleaseDate(release.publishedAt);

  return (
    <>
      {!dismissed && (
        <section
          className="update-banner"
          aria-label={`Доступно обновление ${APP_NAME} v${release.version}`}
        >
          <div className="update-banner-head">
            <span className="update-banner-badge" aria-hidden="true">
              <Sparkles size={13} />
            </span>
            <strong className="update-banner-title">
              Доступно v{release.version}
            </strong>
            <button
              type="button"
              className="update-banner-close"
              aria-label="Скрыть уведомление об обновлении"
              title="Скрыть"
              onClick={dismiss}
            >
              <X size={13} />
            </button>
          </div>
          {downloadStarted && (
            <p className="update-banner-hint" role="status">
              Загрузка открыта. Откройте .dmg и перетащите {APP_NAME} в
              «Программы».
            </p>
          )}
          <div className="update-banner-actions">
            <button
              type="button"
              className="update-banner-primary"
              onClick={() => void startDownload(release.downloadUrl)}
            >
              <ArrowDownToLine size={13} />
              Обновить
            </button>
            <button
              type="button"
              className="update-banner-secondary"
              onClick={() => setChangelogOpen(true)}
            >
              Что нового
            </button>
          </div>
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
                Текущая: v{APP_VERSION}
              </span>
            </div>
            <div className="update-changelog-body selectable-text">
              <MarkdownView
                markdown={
                  release.body ||
                  "Исправления ошибок, улучшения производительности и стабильности."
                }
              />
            </div>
            <p className="update-changelog-guide">
              После скачивания откройте{" "}
              <code>{release.assetName || ".dmg"}</code>, перетащите {APP_NAME}{" "}
              в папку «Программы» с заменой и перезапустите приложение.
            </p>
            <footer className="update-changelog-footer">
              <button
                type="button"
                className="update-changelog-link"
                onClick={() => void startDownload(release.htmlUrl)}
              >
                <ExternalLink size={14} />
                Открыть на GitHub
              </button>
              <button
                type="button"
                className="update-changelog-cta"
                onClick={() => void startDownload(release.downloadUrl)}
              >
                <ArrowDownToLine size={15} />
                Скачать обновление
              </button>
            </footer>
          </div>
        </Modal>
      )}
    </>
  );
}
