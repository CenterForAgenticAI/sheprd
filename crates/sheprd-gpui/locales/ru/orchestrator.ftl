# Разделы Pull request'ы и Задачи на панели активности: задачи, pull request'ы
# и запуски агентов по всем репозиториям в рабочих пространствах окна,
# страница элемента и диалоги запуска или остановки агента.

orchestrator-label = Оркестратор
orchestrator-pull-requests = Запросы на слияние
orchestrator-issues = Задачи
orchestrator-tasks = Задания
orchestrator-no-workspace = Сначала откройте рабочее пространство
orchestrator-activity-bar-off = Запросы на слияние и задачи показываются на панели активности, которая выключена
orchestrator-needs-host = Для запросов на слияние и задач нужен локальный или SSH-хост
orchestrator-opening = Открытие репозиториев…

# Плейсхолдеры полей.
orchestrator-filter-placeholder = Фильтр: заголовок, ID, автор, метка, текст…
orchestrator-message-placeholder = Отправить сообщение агенту…
orchestrator-comment-placeholder = Оставить комментарий…
orchestrator-branch-placeholder = Имя ветки
orchestrator-extra-placeholder = Дополнительные инструкции для агента (необязательно)
orchestrator-model-placeholder = По умолчанию у агента
# Под пустым полем «Модель»: модель, с которой агент запустится вместо своей по умолчанию.
orchestrator-model-picked = Если оставить пустым, запустится с { $model } — последний выбор в чате
# Под режимами отправленного чата: $settings — модель и уровень размышлений,
# с которыми он запускается, например "Opus 5.5 · High".
orchestrator-chat-picked = Запускается с { $settings } — последний выбор в чате

# Заголовок списка, фильтры и сортировка.
orchestrator-no-repositories-yet = Репозиториев пока нет
orchestrator-projects = { $count ->
    [one] { $count } проект
    [few] { $count } проекта
   *[other] { $count } проектов
}
orchestrator-no-github-remote = нет удалённого репозитория GitHub
orchestrator-dispatch-agent = Запустить агента
orchestrator-refresh = Обновить
orchestrator-filters = Фильтры
orchestrator-filter-open = Открытые
orchestrator-filter-mine = Мои
orchestrator-filter-review-requested = Запрошен обзор
orchestrator-has-agent = Есть агент
orchestrator-blocked = Заблокировано
orchestrator-clear-search = Очистить поиск
orchestrator-showing-only = Показаны только
orchestrator-facets-state = СОСТОЯНИЕ
orchestrator-facets-labels = МЕТКИ
orchestrator-facets-status = СТАТУС
orchestrator-facets-priority = ПРИОРИТЕТ
orchestrator-facets-assignee = ИСПОЛНИТЕЛЬ
# Вкладки области списка задач и то, что говорит первая, когда она пуста.
orchestrator-scope-assigned = Назначено мне
orchestrator-scope-opened = Открыто мной
orchestrator-scope-unassigned = Без исполнителя
orchestrator-scope-everyone = Все
orchestrator-scope-assigned-none = Вам ничего не назначено среди открытых
orchestrator-sort-updated = Недавно обновлённые
orchestrator-sort-newest = Сначала новые
orchestrator-sort-oldest = Сначала старые
orchestrator-sort-priority = Приоритет
orchestrator-sort-title = Название
# Метка бэкенда после его имени ($source, например GitHub или Beads).
orchestrator-source-failed = ошибка
orchestrator-source-sign-in = войти
orchestrator-source-unsupported = пока не поддерживается
# Баннер неудачной синхронизации, когда ошибка не называет бэкенд.
orchestrator-source-error = { $source }: { $error }
orchestrator-capped = В { $source } больше { $count } элементов; показаны самые новые и не кэшируются.
orchestrator-newer-schema = Общие данные имеют схему { $found }; этот sheprd понимает до { $known }. Только чтение, пока не обновите.
# Баннер с именем проекта в начале, когда показано несколько проектов.
orchestrator-banner-of = { $project }: { $text }
# Метка проблем в заголовке, для чтения вслух, и список, который она открывает.
orchestrator-problems = { $count ->
    [1] Проект требует внимания
    [one] { $count } проект требует внимания
    [few] { $count } проекта требуют внимания
   *[other] { $count } проектов требуют внимания
}
orchestrator-problems-title = Проблемы синхронизации
orchestrator-problems-copy = Скопировать подробности
# Баннер для проектов, которые синхронизировались, а потом остановились ($projects).
orchestrator-problems-stopped = { $count ->
    [one] { $projects } перестал синхронизироваться
    [few] { $count } проекта перестали синхронизироваться: { $projects }
   *[other] { $count } проектов перестали синхронизироваться: { $projects }
}
# Группа проблем в списке с именами проектов ($projects).
orchestrator-problem-read-only = { $projects }: общие данные созданы более новым Sheprd, поэтому они доступны только для чтения, пока вы не обновитесь
orchestrator-problem-azure = Подключите Azure DevOps, чтобы читать { $projects }
orchestrator-problem-app = GitHub App не установлен для { $projects }
orchestrator-problem-hidden = GitHub не видит { $projects } с этим входом
orchestrator-problem-dolt = Сервер Beads Dolt не запущен для { $projects }
orchestrator-problem-beads-missing = Beads не установлен на компьютере с { $projects }
orchestrator-problem-unreachable = { $count ->
    [one] Не удалось связаться с компьютером, на котором находится { $projects }
    [few] Не удалось связаться с компьютерами ({ $count }), на которых находятся { $projects }
   *[other] Не удалось связаться с компьютерами ({ $count }), на которых находятся { $projects }
}
orchestrator-problem-capped = Для { $projects } показаны только самые новые элементы
# Первые несколько проектов ($names), затем сколько ещё.
orchestrator-problem-more = { $names } и ещё { $count }
orchestrator-problem-fix-install = Установить приложение
orchestrator-problem-fix-github = Аккаунт GitHub
orchestrator-problem-fix-connect = Подключить
orchestrator-problem-fix-dolt = Запустить Dolt
orchestrator-problem-fix-retry = Повторить

# Заголовки колонок списка, заглавными буквами, как в списке.
orchestrator-column-age = ВОЗРАСТ
orchestrator-column-source = ИСТ.
orchestrator-column-run = ЗАПУСК
orchestrator-column-project = ПРОЕКТ
orchestrator-column-title = ЗАГОЛОВОК
orchestrator-column-author = АВТОР
orchestrator-column-assignee = ИСПОЛНИТЕЛЬ
orchestrator-column-pull-request = PR
orchestrator-column-title-branch = ЗАГОЛОВОК · ВЕТКА
orchestrator-column-status = СТАТУС
orchestrator-column-review = ОБЗОР
orchestrator-column-checks = ПРОВЕРКИ
orchestrator-column-size = РАЗМЕР
# Проект строки, когда его содержат checkout'ы на нескольких хостах.
orchestrator-project-hosts = { $project } · хостов: { $count }

# Пустой список. $query — то, что ввёл пользователь.
orchestrator-no-repositories = Нет репозиториев
orchestrator-no-repositories-about = Запросы на слияние и задачи берутся из Git-checkout'ов, в которых находятся ваши рабочие пространства, на этой машине или SSH-хосте. Откройте рабочее пространство в таком checkout'е, чтобы показать их здесь.
orchestrator-loading = Загрузка…
orchestrator-no-issues-match = Нет открытых задач, соответствующих «{ $query }»
orchestrator-no-pull-requests-match = Нет pull request'ов, соответствующих «{ $query }»
orchestrator-no-issues-filtered = Нет открытых задач, подходящих под фильтры
orchestrator-no-pull-requests-filtered = Нет pull request'ов, подходящих под фильтры
orchestrator-no-issues = Нет открытых задач
orchestrator-no-issues-about = Здесь показаны открытые задачи всех репозиториев из ваших рабочих пространств — из GitHub, GitLab и Beads. Выберите задачу, чтобы прочитать её или запустить по ней агента.
orchestrator-no-pull-requests = Нет pull request'ов
orchestrator-no-pull-requests-about = Здесь показаны pull request'ы всех репозиториев из ваших рабочих пространств, с их обзорами и проверками. Выберите pull request, чтобы прочитать его или запустить по нему агента.
orchestrator-no-tasks-match = Нет заданий, соответствующих «{ $query }»
orchestrator-no-tasks-filtered = Нет заданий, подходящих под фильтры
orchestrator-no-tasks = Нет открытых заданий
orchestrator-no-tasks-about = Здесь показаны задания Beads всех проектов из ваших рабочих пространств. Выберите задание, чтобы прочитать его или запустить по нему агента.
orchestrator-clear-filter = Сбросить фильтр

# Страница задания. У заданий Beads такие статусы; статусы проекта показываются как есть.
orchestrator-task-status-blocked = Заблокировано
orchestrator-task-status-closed = Закрыто
orchestrator-task-status-deferred = Отложено
orchestrator-task-status-in-progress = В работе
orchestrator-task-status-open = Открыто
orchestrator-task-unassigned = Без исполнителя
# $name — кому назначено задание, как это называет Beads.
orchestrator-task-assigned = Назначено: { $name }
# Переход к рабочему пространству проекта этого задания.
orchestrator-task-project = Открыть проект
orchestrator-task-acceptance = Критерии приёмки
orchestrator-task-parent = Родительское
orchestrator-task-blocked-by = Заблокировано из-за
orchestrator-task-blocks = Блокирует
orchestrator-task-children = Дочерние
# $count заданий не показаны под заголовком.
orchestrator-task-more = ещё { $count }
# В диалоге запуска агента по заданию. bd — программа Beads.
orchestrator-claims-task = Сначала забирает это задание через bd. Если его уже держит кто-то другой, ничего не запустится.

# Заголовки групп списка.
orchestrator-next-review = Запрошен обзор
orchestrator-next-fix = Исправить
orchestrator-next-merge = Готово к слиянию
orchestrator-next-wait = Ожидание
orchestrator-next-closed = Закрытые и слитые
# Приоритет Beads: P0 — самый срочный.
orchestrator-priority = P{ $priority } · { $priority ->
    [0] срочно
    [1] высокий
    [2] обычный
    [3] низкий
   *[other] backlog
}
orchestrator-no-priority = Без приоритета

# Строка.
# Что читает screen reader для строки; $state — слово провайдера.
orchestrator-row-label = { $identifier } { $title }, { $state }
orchestrator-start-agent = Запустить агента
orchestrator-badge-blocked = заблокировано
orchestrator-badge-draft = черновик
orchestrator-badge-fork = форк
orchestrator-standing-abandoned = заброшено
orchestrator-standing-attention = требует внимания
orchestrator-standing-behind = отстаёт
orchestrator-standing-closed = закрыто
orchestrator-standing-conflicts = конфликты
orchestrator-standing-merged = слито
orchestrator-standing-queued = в очереди
orchestrator-standing-ready = готово
orchestrator-standing-waiting = ожидание
orchestrator-review-yours = ваш обзор
orchestrator-review-approved = одобрено
orchestrator-review-changes = запрошены изменения
orchestrator-review-rejected = отклонено
orchestrator-review-required = нужен обзор
orchestrator-review-suggestions = одобрено с предложениями
orchestrator-review-waiting = ожидание автора
orchestrator-review-dismissed = отклонено
# Как давно строка изменилась, в узкой колонке.
orchestrator-age-now = сейчас
orchestrator-age-minutes = { $count }м
orchestrator-age-hours = { $count }ч
orchestrator-age-days = { $count }д
orchestrator-age-weeks = { $count }н

# Состояние запуска.
orchestrator-status-starting = запускается
orchestrator-status-working = работает
orchestrator-status-needs-input = нужен ввод
orchestrator-status-idle = простаивает
orchestrator-status-done = готово
orchestrator-status-failed = ошибка
orchestrator-status-stopped = остановлен
# $agent — имя агента, например claude; $status — одно из значений выше.
orchestrator-run-status = { $agent } { $status }

# Страница элемента.
orchestrator-tab-conversation = Обсуждение
orchestrator-tab-checks = Проверки
orchestrator-tab-description = Описание
orchestrator-tab-agent = Агент
orchestrator-tab-details = Подробности
# Где открытый элемент находится в списке.
orchestrator-position = { $at } из { $count }
orchestrator-previous = Назад
orchestrator-next = Далее
orchestrator-open-in-browser = Открыть в браузере
orchestrator-close-details = Закрыть подробности
orchestrator-back = Назад
# $parent — идентификатор родительского элемента.
orchestrator-child-of = дочерний для { $parent }
orchestrator-no-description-short = Описания нет.
orchestrator-no-runs = Над этим ещё не работал ни один агент.
orchestrator-earlier-runs = ПРЕДЫДУЩИЕ ЗАПУСКИ
orchestrator-runs-note = Статус берётся из снимка Herdr каждого хоста. Здесь показаны запуски, начатые agent-launcher; только он их обновляет.
# Запуск на этом компьютере, для которого хост не указывается.
orchestrator-host-local = локально
orchestrator-details-key = Ключ
orchestrator-details-identifier = Идентификатор
orchestrator-details-state = Состояние
orchestrator-details-url = URL
orchestrator-details-base = База
orchestrator-details-head = Вершина
orchestrator-details-head-repository = Репозиторий вершины
orchestrator-details-comments = Комментарии
orchestrator-details-review-comments = Комментарии к обзору
orchestrator-details-commits = Коммиты
orchestrator-details-created = Создано
orchestrator-details-updated = Обновлено
orchestrator-delete-bead = Удалить bead…
orchestrator-open-pane = Открыть панель
orchestrator-send = Отправить
orchestrator-stop = Остановить
orchestrator-remove = Удалить

# Блок статуса над страницей элемента.
orchestrator-blocked-by = из-за { $items }
orchestrator-status-sign-in = Войдите в GitHub, чтобы прочитать его статус
orchestrator-status-reading = Чтение pull request'а…
orchestrator-checks-failing = Не проходят проверок: { $failing } из { $total }
orchestrator-checks-running = Проверки выполняются
orchestrator-checks-passed = Проверки пройдены
orchestrator-checks-none = Проверки не сообщались
# $state — слово GitHub для pull request'а, например Open; $base — ветка.
orchestrator-merge-into = { $state } в { $base }
orchestrator-no-agent = Агента пока нет
orchestrator-review-with-agent = Проверить с агентом
orchestrator-open-agent = Открыть агента
orchestrator-merge-menu = Слить ▾
# Факты после заголовка, объединённые через " · ". $ago — как давно, например
# "3 мин назад" или "вчера".
orchestrator-opened-by = { $author } открыл(а) { $ago }
orchestrator-opened = открыто { $ago }
orchestrator-updated = обновлено { $ago }
orchestrator-pull-request-size = +{ $additions } −{ $deletions } в { $files ->
    [one] { $files } файле
   *[other] файлах: { $files }
}

# Вкладка «Проверки». $summary — сводка проверок от GitHub, заглавными буквами.
orchestrator-checks-sign-in = Войдите в GitHub, чтобы прочитать проверки.
orchestrator-checks-reading = Чтение проверок…
orchestrator-checks-heading = ПРОВЕРКИ · { $summary }
orchestrator-checks-review = ОБЗОР
orchestrator-checks-merge = СЛИЯНИЕ
orchestrator-outcome-passed = пройдено
orchestrator-outcome-failed = не пройдено
orchestrator-outcome-pending = выполняется
orchestrator-outcome-skipped = пропущено
orchestrator-no-such-pull-request = GitHub сообщает, что такого pull request'а нет.
orchestrator-no-merge-method = Этот репозиторий не разрешает ни один способ слияния.
# Кнопки способов слияния, как их называет GitHub.
orchestrator-merge-commit = Создать merge-коммит
orchestrator-merge-squash = Squash и слить
orchestrator-merge-rebase = Rebase и слить

# Вкладка «Обсуждение».
orchestrator-conversation-sign-in = Войдите в GitHub, чтобы прочитать обсуждение.
orchestrator-conversation-reading = Чтение обсуждения…
orchestrator-no-comments = Комментариев пока нет.
orchestrator-no-description = Описание не указано.
orchestrator-commented = прокомментировал(а)
orchestrator-reviewed = { $count ->
    [0] проверил(а)
    [one] проверил(а) · { $count } комментарий
    [few] проверил(а) · { $count } комментария
   *[other] проверил(а) · { $count } комментариев
}
orchestrator-summary-approved = одобрили: { $count }
orchestrator-summary-changes = запросили изменения: { $count }
orchestrator-summary-open-threads = { $count ->
    [one] { $count } открытая ветка
    [few] { $count } открытых ветки
   *[other] { $count } открытых веток
}
orchestrator-summary-resolved = решено: { $count }
orchestrator-summary-comments = { $comments ->
    [one] { $comments } комментарий
   *[other] комментариев: { $comments }
} от { $people ->
    [one] { $people } человека
   *[other] человек: { $people }
}
# Свёрнутая решённая ветка; «Показать» разворачивает её.
orchestrator-thread-show = { $replies ->
    [0] Показать
    [one] { $replies } ответ · Показать
   *[other] ответов: { $replies } · Показать
}
orchestrator-thread-resolved = Решено
orchestrator-thread-state-resolved = решено
orchestrator-thread-state-open = открыто
orchestrator-replies = { $count ->
    [one] { $count } ответ
    [few] { $count } ответа
   *[other] { $count } ответов
}
orchestrator-comment = Комментировать
# Отмечает автора, который является приложением, а не человеком.
orchestrator-bot = бот
# Заглушки для медиа в описании или комментарии.
orchestrator-markdown-image = [изображение]
orchestrator-markdown-video = [видео]

# Запуск агента.
orchestrator-on-host = на { $host }
orchestrator-this-machine = этой машине
orchestrator-close = Закрыть
orchestrator-cancel = Отмена
orchestrator-dispatch = Запустить
orchestrator-section-prompt = ПРОМПТ
orchestrator-section-agent = АГЕНТ
orchestrator-section-host = ХОСТ
orchestrator-section-model = МОДЕЛЬ
orchestrator-section-mode = РЕЖИМ
orchestrator-section-branch = ВЕТКА
orchestrator-section-extra = ДОПОЛНИТЕЛЬНЫЕ ИНСТРУКЦИИ
# Промпт, поставляемый с приложением, рядом с собственными профилями репозитория.
orchestrator-profile-built-in = встроенный
# Профиль, который обзор отправляет вместо встроенного промпта и его ограничений.
orchestrator-profile-replaces = { $name } (заменяет встроенный)
orchestrator-agents-failed = Не удалось обнаружить агентов. Выберите хост, чтобы повторить попытку.
orchestrator-agents-looking = Поиск установленных агентов…
orchestrator-agents-none = На этом хосте не установлен поддерживаемый агент.
# Где работает запущенный агент: в собственной терминальной программе или в чате Sheprd.
orchestrator-run-terminal = Терминал
orchestrator-run-chat = Чат
orchestrator-agents-no-chat = Ни один установленный агент не может здесь запуститься в чате. Выберите «Терминал» или разрешите его чат в «Настройки > Чат».
orchestrator-problem-agent = Выберите агента, установленного на этом хосте.
orchestrator-problem-branch = Такое имя ветки не подходит для Git.
orchestrator-problem-extra = Дополнительные инструкции ограничены 16 КиБ.
orchestrator-problem-model = Имя модели пишется без пробелов и не начинается с дефиса.
# Хосты, на которые можно отправить запуск.
orchestrator-host-best = лучший
orchestrator-host-working = { $count } работает
orchestrator-host-has-repository = репозиторий здесь
orchestrator-host-clones = сначала клонирует

# Подтверждения. $agent — имя агента; $branch — ветка; $id — идентификатор bead.
orchestrator-confirm-stop-title = Остановить { $agent }?
orchestrator-confirm-stop-body = Отправляет агенту Esc, затем Ctrl-C. Рабочее дерево сохраняется.
orchestrator-confirm-remove-run-title = Удалить запуск?
orchestrator-confirm-remove-run-body = Забывает этот неудачный запуск. У него нет рабочего дерева для удаления.
orchestrator-confirm-remove-worktree-title = Удалить рабочее дерево?
orchestrator-confirm-remove-worktree-body = Удаляет checkout ветки { $branch }, отбрасывая незакоммиченные изменения. Закоммиченная работа остаётся в ветке.
# $action — кнопка способа слияния, например «Squash и слить».
orchestrator-confirm-merge-title = { $action } #{ $number }?
# $head — начало хеша head-коммита.
orchestrator-confirm-merge-body = Сливает pull request #{ $number } на head-коммите { $head }; GitHub откажет, если ветка сдвинулась с тех пор.
orchestrator-merge = Слить
orchestrator-confirm-delete-bead-title = Удалить { $id } навсегда?
orchestrator-confirm-delete-bead-body = Запускает bd delete --force. Это нельзя отменить, и элемент будет удалён для всех, кто использует этот .beads.
orchestrator-delete = Удалить
orchestrator-dismiss = Закрыть

# Что сделал завершённый action, в баннере.
orchestrator-starting-agent = Запуск агента…
orchestrator-done-started = Агент запущен
orchestrator-done-recovered = Терминал агента восстановлен; начальный промпт не был отправлен повторно
orchestrator-done-adopted = Управление передано проверенному текущему процессу
orchestrator-adopt = Взять текущий процесс под управление
orchestrator-confirm-adopt-body = У этого старого запуска нет исторического подтверждения владения. Это не доказывает, что текущий процесс — его исходный агент. Передать этому запуску управление текущим процессом, показанным ниже? «Отмена» ничего не меняет.
    Хост: { $host }
    Терминал: { $terminal }
    Checkout: { $cwd }
    Текущий процесс: { $process }
orchestrator-restart = Перезапустить агента
orchestrator-confirm-restart-body = Завершить проверенного агента этого запуска и запустить его снова в том же checkout с сохранёнными моделью и начальным промптом. Изменения в checkout сохранятся.
orchestrator-done-stopped = Агент остановлен
orchestrator-done-sent = Сообщение отправлено
orchestrator-done-removed = Запуск удалён
orchestrator-done-dolt-started = Dolt запущен
orchestrator-done-bead-deleted = Bead удалён
