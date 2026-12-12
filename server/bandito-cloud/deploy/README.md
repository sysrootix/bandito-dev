# Bandito Cloud

Сервис слушает только 127.0.0.1:4410. Конфигурация `bandito.caddy` рассчитана
на один локальный прокси. Сервер принимает крайний справа IP из
`X-Forwarded-For` или запасной `X-Real-IP` только от loopback.
Лимиты общие для одного процесса и сбрасываются при перезапуске.

Для уведомлений передайте `TELEGRAM_BOT_TOKEN` и `TELEGRAM_CHAT_ID`
через защищённый EnvironmentFile сервиса bandito-cloud. Если одной из
переменных нет, уведомления отключены.

## Резервные копии на tokyo

Нужны sqlite3, gzip, GNU find и штатный bandito-cloud.service.
Выполнить от root из каталога deploy после установки сервера.

```sh
install -m 0755 backup-bandito-db.sh /usr/local/bin/
install -m 0644 bandito-backup.service bandito-backup.timer /etc/systemd/system/
systemctl daemon-reload
systemctl start bandito-backup.service
systemctl enable --now bandito-backup.timer
systemctl list-timers bandito-backup.timer
```

Таймер запускает копирование в 03:15 UTC. Скрипт проверяет SQLite и gzip
перед публикацией архива в `/var/lib/bandito-cloud/backups/`. После успешной
копии удаляет свои архивы старше 14 дней. При смене BANDITO_DATA_DIR
обновите и резервный сервис. Для запуска нужны права на каталог базы.

Архивы содержат всю базу и остаются на той же машине. Учитывайте место
для 14 архивов, временной распакованной базы и нового архива. Для защиты
от потери сервера нужна отдельная внешняя копия.
