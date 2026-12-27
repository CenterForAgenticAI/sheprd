# Страница GitLab в меню аккаунта: каждый экземпляр GitLab, который читает
# Orchestrator, токен, с которым он читается, и подключение или вставка токена.
# $host — адрес экземпляра, например gitlab.com; $user — имя пользователя GitLab.

gitlab-menu-close = Закрыть
gitlab-menu-no-store = Это окно не хранит токены GitLab.

# Откуда берётся токен экземпляра, показывается как $from в строках ниже.
# $checkout — имя папки.
gitlab-menu-from-envrc-of = из .envrc в { $checkout }
gitlab-menu-from-envrc = из .envrc проекта
gitlab-menu-from-environment = из GITLAB_TOKEN
gitlab-menu-from-connected = подключено здесь
gitlab-menu-from-saved = сохранено здесь
gitlab-menu-from-cli = из GitLab CLI (glab)

gitlab-menu-plain = Чтение по обычному HTTP, поэтому токен не отправляется. Используйте remote https:// для приватных проектов.
gitlab-menu-looking = Поиск токена…
gitlab-menu-not-connected-note = Не подключено. Публичные проекты всё равно отображаются; подключитесь для приватных.
gitlab-menu-no-token-note = Нет токена. Публичные проекты всё равно отображаются; задайте GITLAB_TOKEN в .envrc проекта, войдите через glab или вставьте токен для приватных.
gitlab-menu-checking = Проверка токена { $from }…
gitlab-menu-signed-in = Вход выполнен как { $user }, { $from }.
gitlab-menu-refused-connect = GitLab отклонил токен { $from }. Подключитесь снова или вставьте новый.
gitlab-menu-refused = GitLab отклонил токен { $from }. Вставьте новый.
gitlab-menu-environment-refused = GitLab отклонил GITLAB_TOKEN. Измените его или уберите в оболочке: сохранённый здесь токен используется только после него.
gitlab-menu-envrc-refused = GitLab отклонил токен { $from }. Измените его там: он используется первым.
gitlab-menu-failed = { $error }. Токен: { $from }.
gitlab-menu-record-failed = { $error }. Сохранение или удаление токена заменяет их.
gitlab-menu-paste-first = Сначала вставьте токен доступа.
gitlab-menu-saved = Сохранено. GitLab на { $host } определяет этот токен как { $user }.
gitlab-menu-removed = Удалён сохранённый вход GitLab для { $host }.
gitlab-menu-connected = Подключено. GitLab на { $host } входит как { $user }.

# Кнопки карточки.
gitlab-menu-connect-again = Подключить снова
gitlab-menu-connect = Подключить
gitlab-menu-disconnect = Отключить
gitlab-menu-forget = Забыть

# Метка карточки: откуда её токен, кратко.
gitlab-menu-chip-connected = подключено
gitlab-menu-chip-saved = сохранённый токен
gitlab-menu-chip-none = нет токена
gitlab-menu-not-connected = Не подключено
# Рядом с карточкой, чей токен в .envrc рабочей копии; $checkout — папка.
gitlab-menu-from-folder = из { $checkout }/

# Страница, когда ни у одного экземпляра ещё нет токена.
gitlab-menu-connect-host = Подключить { $host }
gitlab-menu-welcome-title = Подключите аккаунт GitLab
gitlab-menu-welcome-body = Orchestrator читает issues с { $host }. Публичные проекты отображаются без аккаунта; подключитесь для приватных.
# $checkout — папка, чей remote указывает на экземпляр.
gitlab-menu-welcome-body-for = Orchestrator читает issues с { $host } для { $checkout }. Публичные проекты отображаются без аккаунта; подключитесь для приватных.
# $hosts — другие экземпляры, перечисленные через запятую.
gitlab-menu-also-read = Также читаются: { $hosts }
gitlab-menu-use-token-instead = Использовать токен доступа вместо этого
gitlab-menu-paste-token = Вставить токен доступа
gitlab-menu-already-set-up = Уже настроено? GITLAB_TOKEN в .envrc проекта или в оболочке, а также glab подхватываются автоматически.

# Подключение через подтверждение устройства GitLab.
gitlab-menu-asking = Запрашиваем код у GitLab…
gitlab-menu-approve-code = Подтвердите этот код в GitLab:
gitlab-menu-open = Открыть GitLab
gitlab-menu-copied = Скопировано
gitlab-menu-copy-code = Скопировать код
gitlab-menu-cancel = Отмена
gitlab-menu-waiting = Эта страница обновится, когда GitLab получит подтверждение.

# Форма вставки токена.
gitlab-menu-form-note = Для экземпляра без кнопки «Подключить». Токену нужна область read_api; перед сохранением у GitLab спрашивается, кем он подписан, и только по HTTPS. GITLAB_TOKEN в .envrc проекта или в оболочке используется раньше него.
gitlab-menu-instance = Экземпляр
gitlab-menu-token = Personal access token
gitlab-menu-paste-for-instance = Вставьте токен для экземпляра…
gitlab-menu-form-cancel = Отмена
gitlab-menu-check-and-save = Проверить и сохранить
gitlab-menu-add-instance = + Добавить экземпляр
