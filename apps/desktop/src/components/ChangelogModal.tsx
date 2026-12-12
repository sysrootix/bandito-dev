import { changelog, whatsNew } from "../lib/changelog";
import { useI18n } from "../lib/i18n";
import { Modal } from "./shared";

export function ChangelogModal({ close }: { close: () => void }) {
  const { locale } = useI18n();
  return (
    <Modal title={whatsNew[locale]} close={close}>
      <div style={{ maxHeight: "60vh", overflowY: "auto" }}>
        {Object.entries(changelog).map(([version, notes]) => (
          <section
            key={version}
            style={{ padding: "12px 0", borderTop: "1px solid var(--line)" }}
          >
            <strong style={{ color: "var(--accent)" }}>v{version}</strong>
            <p style={{ margin: "4px 0", lineHeight: 1.55 }}>{notes[locale]}</p>
          </section>
        ))}
      </div>
    </Modal>
  );
}
