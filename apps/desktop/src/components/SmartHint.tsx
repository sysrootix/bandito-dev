import { useState, type ReactNode } from "react";
import { Sparkles, X } from "lucide-react";
import "./smart-hint.css";

const PREFIX = "bandito.hint.dismissed.";

export function isHintDismissed(id: string): boolean {
  try {
    return localStorage.getItem(PREFIX + id) === "1";
  } catch {
    return false;
  }
}

export function dismissHint(id: string) {
  try {
    localStorage.setItem(PREFIX + id, "1");
  } catch {
    // Still dismissed in component state.
  }
}

export function SmartHint({
  id,
  title,
  description,
  ctaLabel,
  onCta,
  icon,
  onDismiss,
}: {
  id: string;
  title: string;
  description?: string;
  ctaLabel?: string;
  onCta?: () => void;
  icon?: ReactNode;
  onDismiss?: () => void;
}) {
  const [hidden, setHidden] = useState(() => isHintDismissed(id));

  if (hidden) return null;

  function handleDismiss() {
    dismissHint(id);
    setHidden(true);
    onDismiss?.();
  }

  return (
    <aside className="smart-hint" role="region" aria-label={title}>
      <span className="smart-hint-icon" aria-hidden="true">
        {icon ?? <Sparkles size={16} />}
      </span>
      <div className="smart-hint-copy">
        <strong>{title}</strong>
        {description && <p>{description}</p>}
      </div>
      <div className="smart-hint-actions">
        {ctaLabel && onCta && (
          <button type="button" className="smart-hint-cta" onClick={onCta}>
            {ctaLabel}
          </button>
        )}
        <button
          type="button"
          className="smart-hint-close"
          aria-label="Скрыть подсказку"
          title="Скрыть"
          onClick={handleDismiss}
        >
          <X size={15} />
        </button>
      </div>
    </aside>
  );
}
