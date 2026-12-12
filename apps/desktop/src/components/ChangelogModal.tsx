import { changelog, whatsNew } from "../lib/changelog";
import { useI18n } from "../lib/i18n";
import { Modal } from "./shared";

export function ChangelogModal({ close }: { close: () => void }) {
  const { locale } = useI18n();
  return (
    <Modal title={whatsNew[locale]} close={close}>
      <div style={{ maxHeight: "64vh", overflowY: "auto", paddingRight: 4 }}>
        {Object.entries(changelog).map(([version, notes], idx) => (
          <section
            key={version}
            style={{
              padding: idx === 0 ? "4px 0 14px" : "14px 0",
              borderTop: idx === 0 ? "none" : "1px solid var(--line)",
            }}
          >
            <strong
              style={{
                color: "var(--accent)",
                fontSize: 14,
                letterSpacing: "-0.01em",
              }}
            >
              v{version}
            </strong>
            <ul
              style={{
                margin: "8px 0 0",
                paddingLeft: 18,
                display: "flex",
                flexDirection: "column",
                gap: 6,
                lineHeight: 1.5,
                fontSize: 13.5,
                color: "var(--text)",
              }}
            >
              {notes[locale].map((item, i) => (
                <li key={i}>{item}</li>
              ))}
            </ul>
          </section>
        ))}
      </div>
    </Modal>
  );
}
