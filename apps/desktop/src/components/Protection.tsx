import { useEffect, useState } from "react";
import {
  Check,
  ChevronDown,
  Cloud,
  Fingerprint,
  Github,
  HardDrive,
  KeyRound,
  Laptop,
  Plus,
  RefreshCw,
  ShieldCheck,
  Smartphone,
} from "lucide-react";
import { DEFAULT_VAULT_DIR } from "../config/brand";
import { backend, isDesktop } from "../lib/backend";
import type { SecretMeta, SyncStatus } from "../lib/model";
import { errorMessage, Modal, Toggle } from "./shared";
import type { SettingsProps } from "./Connections";

export function Protection({
  settings,
  save,
  busy,
  report,
}: SettingsProps & { report: (s: string) => void }) {
  const [status, setStatus] = useState<SyncStatus | null>(null),
    [url, setUrl] = useState("");
  const [secrets, setSecrets] = useState<SecretMeta[]>([]),
    [pending, setPending] = useState(false);
  const [modal, setModal] = useState(false),
    [name, setName] = useState(""),
    [value, setValue] = useState(""),
    [note, setNote] = useState("");
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    backend
      .status()
      .then((s) => {
        if (live) {
          setStatus(s);
          setUrl(s.remote_url || "");
        }
      })
      .catch((e) => {
        if (live) report(errorMessage(e));
      });
    backend
      .listSecrets()
      .then((s) => {
        if (live) setSecrets(s);
      })
      .catch((e) => {
        if (live) report(errorMessage(e));
      });
    return () => {
      live = false;
    };
  }, [report]);
  const close = () => {
    setModal(false);
    setValue("");
    setName("");
    setNote("");
    setError("");
  };
  const confirmed = status?.is_git_repo && status.remote_url && status.synced;
  return (
    <div className="page">
      <h1>Защита</h1>
      <section>
        <h2>Ваши устройства и сохранность</h2>
        {settings.devices.map((device) => {
          const Icon =
            device.id === "mac"
              ? Laptop
              : device.id === "iphone"
                ? Smartphone
                : device.id === "github"
                  ? Github
                  : Cloud;
          return (
            <div key={device.id} className="setting-row underline">
              <span className="glyph">
                <Icon />
              </span>
              <div className="row-copy">
                <strong>{device.name}</strong>
                <small>{device.subtitle}</small>
              </div>
              <span
                className={
                  "device-status" +
                  (device.enabled || (device.id === "github" && confirmed)
                    ? " connected"
                    : "")
                }
              >
                {device.id === "github" && confirmed
                  ? isDesktop
                    ? "Синхронизировано"
                    : "Демо-копия"
                  : device.status}
              </span>
            </div>
          );
        })}
      </section>
      <section className="backup">
        <div className="section-line">
          <Github size={19} />
          <h2>Резервная копия</h2>
        </div>
        <p className="muted">Укажите адрес своего приватного репозитория.</p>
        <form
          className="inline-form"
          onSubmit={async (e) => {
            e.preventDefault();
            setPending(true);
            try {
              const s = await backend.sync(url.trim());
              setStatus(s);
              setUrl(s.remote_url || "");
              report(
                isDesktop
                  ? "Копия синхронизирована."
                  : "Демо-копия обновлена в этом окне.",
              );
            } catch (e) {
              report(errorMessage(e));
            } finally {
              setPending(false);
            }
          }}
        >
          <input
            aria-label="Адрес репозитория"
            placeholder="https://github.com/имя/память"
            autoCapitalize="none"
            spellCheck={false}
            value={url}
            onChange={(e) => setUrl(e.target.value)}
          />
          <button disabled={pending || !url.trim()} className="primary">
            <RefreshCw size={14} />
            {pending ? "Синхронизация…" : "Синхронизировать"}
          </button>
        </form>
        <details className="restore">
          <summary>
            <ShieldCheck size={17} />
            Проверить: если сломается MacBook?
            <ChevronDown size={15} />
          </summary>
          <ol>
            <li>
              <strong>Проверьте копию</strong>
              <small>
                {confirmed
                  ? isDesktop
                    ? "Хранилище подтвердило синхронизацию."
                    : "В этом демо копия существует только в памяти окна."
                  : "Сначала синхронизируйте память с приватным хранилищем."}
              </small>
            </li>
            <li>
              <strong>На новом Mac</strong>
              <small>
                Скачайте из репозитория копию папки памяти и положите её в
                домашнюю папку под именем {DEFAULT_VAULT_DIR}.
              </small>
            </li>
            <li>
              <strong>Откройте приложение</strong>
              <small>
                Проверьте последнюю запись и список задач. Для зашифрованных
                секретов понадобится отдельно сохранённый ключ.
              </small>
            </li>
          </ol>
        </details>
      </section>
      <section>
        <div className="section-line">
          <h2>Секреты</h2>
          <button className="pill" onClick={() => setModal(true)}>
            <Plus size={13} />
            Добавить
          </button>
        </div>
        <div className="setting-row">
          <span className="glyph">
            <Fingerprint />
          </span>
          <div className="row-copy">
            <strong>Подтверждать через Touch ID</strong>
            <small>Для записи секретов на этом Mac</small>
          </div>
          <Toggle
            label="Touch ID"
            checked={settings.touch_id_secrets}
            disabled={busy}
            onChange={() =>
              save({
                ...settings,
                touch_id_secrets: !settings.touch_id_secrets,
              })
            }
          />
        </div>
        {secrets.length ? (
          secrets.map((s) => (
            <div key={s.name} className="setting-row underline">
              <KeyRound size={17} />
              <div className="row-copy">
                <strong>{s.name}</strong>
                <small>{s.note}</small>
              </div>
              <span className="masked">••••••</span>
            </div>
          ))
        ) : (
          <div className="empty">
            <HardDrive size={15} /> Сохранённых секретов пока нет
          </div>
        )}
      </section>
      {modal && (
        <Modal title="Добавить секрет" close={close}>
          <form
            className="fields"
            onSubmit={async (e) => {
              e.preventDefault();
              setPending(true);
              setError("");
              try {
                await backend.setSecret(name.trim(), value, note.trim());
                setValue("");
                setSecrets(await backend.listSecrets());
                close();
              } catch (e) {
                setError(errorMessage(e));
              } finally {
                setPending(false);
              }
            }}
          >
            <label>
              Название
              <input
                autoFocus
                value={name}
                onChange={(e) => setName(e.target.value)}
              />
            </label>
            <label>
              Значение
              <input
                type="password"
                autoComplete="new-password"
                value={value}
                onChange={(e) => setValue(e.target.value)}
              />
            </label>
            <label>
              Описание
              <input value={note} onChange={(e) => setNote(e.target.value)} />
            </label>
            {error && <p role="alert">{error}</p>}
            <button
              className="primary"
              disabled={pending || !name.trim() || !value}
            >
              <Check size={15} />
              Сохранить секрет
            </button>
          </form>
        </Modal>
      )}
    </div>
  );
}
