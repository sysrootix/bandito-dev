import { useEffect, useRef, useState } from "react";
import { Download, Paperclip } from "lucide-react";
import {
  attachmentBlob,
  downloadAttachment,
  mediaType,
} from "../lib/noteAttachments";
import { errorMessage } from "./shared";

export function NoteAttachment({
  topicId,
  filename,
  label,
  embed,
}: {
  topicId: string;
  filename: string;
  label: string;
  embed: boolean;
}) {
  const mime = embed && mediaType(filename);
  const element = useRef<HTMLSpanElement>(null);
  const [url, setUrl] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    if (!mime || !element.current) return;
    let live = true;
    let objectUrl = "";
    const observer = new IntersectionObserver(
      ([entry]) => {
        if (!entry.isIntersecting) return;
        observer.disconnect();
        attachmentBlob(topicId, filename)
          .then((blob) => {
            if (live) {
              objectUrl = URL.createObjectURL(blob);
              setUrl(objectUrl);
            }
          })
          .catch((e) => {
            if (live) setError(errorMessage(e));
          });
      },
      { rootMargin: "200px" },
    );
    observer.observe(element.current);
    return () => {
      live = false;
      observer.disconnect();
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  }, [topicId, filename, mime]);
  const chip = (
    <button
      type="button"
      className="md-file"
      disabled={saving}
      title={"Скачать " + label}
      aria-label={"Скачать " + label}
      onClick={async () => {
        setSaving(true);
        try {
          await downloadAttachment(topicId, filename);
        } catch (e) {
          setError(errorMessage(e));
        } finally {
          setSaving(false);
        }
      }}
    >
      <Paperclip size={14} />
      {label}
      <Download size={13} />
    </button>
  );
  return (
    <span ref={element} className={mime ? "md-media" : "md-attachment"}>
      {mime &&
        url &&
        !error &&
        (mime.startsWith("video/") ? (
          <video
            src={url}
            controls
            preload="metadata"
            aria-label={label}
            onError={() => setError("Предпросмотр видео недоступен.")}
          />
        ) : (
          <img
            src={url}
            alt={label}
            onError={() => setError("Предпросмотр фото недоступен.")}
          />
        ))}
      {chip}
      {error && <small role="status">{error}</small>}
    </span>
  );
}
