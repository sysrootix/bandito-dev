import { useState } from "react";
import {
  AudioLines,
  Blocks,
  CalendarDays,
  Check,
  ChevronRight,
  Cpu,
  FileText,
  FolderOpen,
  LockKeyhole,
  MessageCircle,
  Notebook,
  Podcast,
  Send,
  Sparkles,
} from "lucide-react";
import type { Topic, VaultSettings } from "../lib/model";
import { Modal, Toggle } from "./shared";
export type SettingsProps = {
  settings: VaultSettings;
  save: (s: VaultSettings) => Promise<boolean>;
  busy: boolean;
};
const providerIcons = [AudioLines, MessageCircle, Sparkles, Cpu];
const sourceIcons = [Podcast, Send, Notebook, FileText, CalendarDays];
export function Connections({
  topics,
  settings,
  save,
  busy,
}: SettingsProps & { topics: Topic[] }) {
  const [plugin, setPlugin] = useState("");
  const changeAi = (
    id: string,
    patch: Partial<VaultSettings["ai_connections"][number]>,
  ) =>
    save({
      ...settings,
      ai_connections: settings.ai_connections.map((a) =>
        a.id === id ? { ...a, ...patch } : a,
      ),
    });
  return (
    <div className="page">
      <h1>Связи</h1>
      <section>
        <h2>Какие нейросети знают вашу память</h2>
        <p className="muted">
          Выберите, какие темы можно открыть каждому помощнику.
        </p>
        {settings.ai_connections.map((ai, index) => {
          const Icon = providerIcons[index % providerIcons.length];
          return (
            <article className="connection" key={ai.id}>
              <div className="setting-row">
                <span className="glyph">
                  <Icon />
                </span>
                <div className="row-copy">
                  <strong>{ai.name}</strong>
                  <small>{ai.description}</small>
                </div>
                <Toggle
                  label={ai.name}
                  checked={ai.enabled}
                  disabled={busy}
                  onChange={() => changeAi(ai.id, { enabled: !ai.enabled })}
                />
              </div>
              <div className="permission-chips">
                {topics.map((t) => {
                  const allowed = ai.allowed_topics.includes(t.id);
                  return (
                    <button
                      key={t.id}
                      className={allowed ? "permitted" : ""}
                      aria-pressed={allowed}
                      disabled={busy}
                      aria-label={ai.name + " · " + t.title}
                      onClick={() =>
                        changeAi(ai.id, {
                          allowed_topics: allowed
                            ? ai.allowed_topics.filter((id) => id !== t.id)
                            : [...ai.allowed_topics, t.id],
                        })
                      }
                    >
                      {allowed ? (
                        <Check size={12} />
                      ) : (
                        <LockKeyhole size={11} />
                      )}{" "}
                      {t.title}
                    </button>
                  );
                })}
              </div>
            </article>
          );
        })}
        {!settings.ai_connections.length && (
          <p className="empty">Подключения ещё не настроены.</p>
        )}
      </section>
      <section>
        <h2>Откуда память пополняется сама</h2>
        {settings.app_sources.map((source, i) => {
          const Icon = sourceIcons[i % sourceIcons.length];
          return (
            <div key={source.id} className="setting-row underline">
              <span className="glyph">
                <Icon />
              </span>
              <div className="row-copy">
                <strong>{source.name}</strong>
                <small>{source.description}</small>
              </div>
              <Toggle
                label={source.name}
                checked={source.enabled}
                disabled={busy}
                onChange={() =>
                  save({
                    ...settings,
                    app_sources: settings.app_sources.map((s) =>
                      s.id === source.id ? { ...s, enabled: !s.enabled } : s,
                    ),
                  })
                }
              />
            </div>
          );
        })}
        {!settings.app_sources.length && (
          <p className="empty">Источники ещё не настроены.</p>
        )}
      </section>
      <section>
        <h2>Плагины сообщества</h2>
        <div className="plugin-strip">
          {["Папка с файлами", "Встречи Granola"].map((name, i) => (
            <button key={name} onClick={() => setPlugin(name)}>
              {i ? <Blocks size={19} /> : <FolderOpen size={19} />} {name}
              <ChevronRight size={15} />
            </button>
          ))}
        </div>
      </section>
      {plugin && (
        <Modal title={plugin} close={() => setPlugin("")}>
          <p>
            {plugin === "Встречи Granola"
              ? "Импортирует заметки со встреч из экспорта Granola. Итоги и задачи появляются в выбранной теме."
              : "Импортирует текстовые файлы и Markdown из локальной папки. Каждый файл становится отдельной заметкой в теме."}
          </p>
        </Modal>
      )}
    </div>
  );
}
