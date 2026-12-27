# Раздел «Автоматизации» в панели активности: скрипты, которые sheprd-automate
# запускает на каждом хосте, их запуски и диалоги подтверждения скрипта или
# установки sheprd-automate. $host — имя хоста; $name — имя скрипта в том виде,
# в каком его написал автор.

automations-title = Автоматизации
automations-mode-hosts = Хосты
automations-mode-timeline = Хронология
automations-mode-samples = Примеры
automations-updating = Обновление…
automations-refresh = Обновить
# Счётчик в заголовке: сколько токенов агенты израсходовали сегодня
# относительно лимитов хостов. $used и $cap — краткие числа, например 340k или 1.2M.
automations-meter = { $used } / { $cap } токенов сегодня
# Как называется эта машина, когда её ничто другое не называет: заголовок
# карточки хоста и внутри фраз вроде «этот компьютер ещё не прочитан».
automations-this-computer = Этот компьютер
automations-this-computer-name = этот компьютер

# Карточка хоста.
automations-no-hosts = Ни один хост не подключён.
automations-reading = Чтение…
automations-missing-here = sheprd-automate здесь не установлен, и это приложение его не поставляет.
automations-missing-host = sheprd-automate не установлен на этом хосте.
automations-no-scripts = Скриптов пока нет. Положите один в .herdr/automations/ репозитория, проверьте его командой `sheprd-automate check`, затем подтвердите его здесь.
automations-browse-samples = Открыть примеры
automations-samples-intro = Готовые скрипты, показывающие, что умеют автоматизации Sheprd. Добавленный пример становится вашим личным скриптом, который после проверки и подтверждения выполняется во всех репозиториях, выбранных в «Запускается в».
automations-samples-no-repo = Автоматизации пока не выполняются ни в одном репозитории. Перед добавлением примера выберите репозитории в «Запускается в» выше.
# Кнопка в заголовке с названием репозиториев, в которых выполняются
# автоматизации, и их список.
automations-repos-runs-on = Запускается в
automations-repos-none = нет репозитория
# $names — имена первых репозиториев через ", "; $more — сколько ещё есть.
automations-repos-more = { $names } +{ $more }
automations-repos-hint = Автоматизации выполняются только в отмеченных репозиториях: загружаются их собственные скрипты, а ваши личные скрипты и примеры проходят через них.
automations-repos-empty = На подключённом хосте не открыт и неизвестен ни один Git-репозиторий.
automations-sample-add = Добавить
automations-sample-added = Добавлено
automations-sample-show-script = Показать скрипт
automations-sample-hide-script = Скрыть скрипт
automations-doing-install-sample = Добавление примера…
automations-sample-pr-gate-name = Ворота PR
automations-sample-pr-gate-category = Запросы на слияние
automations-sample-pr-gate-schedule = каждые 30 мин или из чата
automations-sample-pr-gate-description = Проходит по каждому открытому pull request с открытым агентом или только по pull request этого чата, если запущено из «Автоматизации» под + в чате. Проверяет конфликты слияния, ждёт завершения CI и ревью Greptile и отправляет агенту этого PR то, что не прошло. Зелёный pull request не тратит ход агента.
automations-sample-review-spaces-name = Ревью выбранных пространств
automations-sample-review-spaces-category = Ревью
automations-sample-review-spaces-schedule = из боковой панели
automations-sample-review-spaces-description = Выберите пространства в боковой панели Sheprd (Shift для диапазона, Command чтобы добавить или убрать одно), щёлкните их правой кнопкой и запустите: каждое пространство получит новую вкладку с чатом Claude, который делает ревью работы в его ветке. Запущенная без выбора, автоматизация делает ревью каждого открытого пространства репозитория.
automations-sample-pr-greptile-five-name = PR Greptile 5/5
automations-sample-pr-greptile-five-category = Запросы на слияние
automations-sample-pr-greptile-five-schedule = каждые 15 мин
automations-sample-pr-greptile-five-description = Проверяет каждый открытый pull request с открытой вкладкой агента. Если оценка ревью Greptile ниже 5/5, отправляет агенту в этой вкладке промпт с просьбой довести до 5/5, закрыть все обсуждения, заново запустить Greptile и повторять до 5/5.
automations-sample-pr-fix-ci-name = Исправить ошибки CI в PR
automations-sample-pr-fix-ci-category = Запросы на слияние
automations-sample-pr-fix-ci-schedule = когда CI падает в PR
automations-sample-pr-fix-ci-description = Отправляет промпт открытому агенту pull request, как только GitHub сообщает о сбое CI: когда проверки коммита завершились и хотя бы одна не прошла, агент получает имена неудачных проверок, чтобы посмотреть журналы, исправить сбой и запушить. Каждый коммит вызывает один промпт, а занятый агент получает его после текущего хода.
automations-sample-triage-issues-name = Разбор issue в PR
automations-sample-triage-issues-category = Issue
automations-sample-triage-issues-schedule = по будням в 09:00
automations-sample-triage-issues-description = Подтягивает открытые issue репозитория, ранжирует их по важности (метки приоритета, реакции и активность), пропускает уже взятые в работу, создаёт для каждой важнейшей issue новое рабочее пространство и рабочее дерево с нативным чатом агента, просит спланировать исправление, а затем реализует его, коммитит, пушит и открывает PR.
automations-sample-spare-quota-issues-name = Потратить свободную квоту Claude на issue
automations-sample-spare-quota-issues-category = Issue
automations-sample-spare-quota-issues-schedule = каждые 2 ч
automations-sample-spare-quota-issues-description = Каждые два часа читает использование плана Claude на этом хосте. Если при текущем темпе к моменту сброса недельного окна останется хотя бы 20%, а 5-часовое окно сессии не заканчивается, берёт важнейшую открытую issue, которую никто не начал, и открывает новое рабочее пространство с нативным чатом Claude, чтобы исправить её и открыть pull request.
automations-sample-nightly-ci-name = Ночной исправитель CI в main
automations-sample-nightly-ci-category = Проверка
automations-sample-nightly-ci-schedule = пн-пт в 03:00
automations-sample-nightly-ci-description = По ночам рабочих дней обновляет main по fast-forward, запускает команду проверки репозитория и при её сбое открывает чат агента в свежем рабочем дереве с хвостом ошибки.
automations-sample-security-check-name = Проверка безопасности с находками в рабочем дереве
automations-sample-security-check-category = Безопасность
automations-sample-security-check-schedule = из пространства или чата
automations-sample-security-check-description = Выполняется в выбранном пространстве (или из любого чата в рабочем дереве). Показывает полосу прогресса в правой панели ACP рабочего дерева и открывает вкладку чата Claude, который проверяет ветку на проблемы безопасности и публикует находки в общую панель рейла рабочего дерева.
automations-sample-local-review-name = Локальное ревью каждого коммита
automations-sample-local-review-category = Ревью
automations-sample-local-review-schedule = при каждом коммите
automations-sample-local-review-description = Наблюдает за каждым открытым пространством репозитория. Когда коммит устоялся 90 секунд, чат ревьюера только для чтения (один на пространство, переиспользуется для каждого коммита, не может запускать команды или править файлы) делает ревью изменений с прошлого ревью и публикует панель «Ревью» в правую панель рабочего дерева: находки по серьёзности с кнопкой «Исправить», которая готовит исправление в чате, откуда вы её нажали, либо результат «Чисто». Измените REVIEWER, чтобы выбрать агента, и WHEN, чтобы делать ревью при push.
automations-enable = Включить автоматизации
# $version — версия sheprd-automate, например 0.4.2.
automations-update-to = Обновить до { $version }
automations-daemon-up = Демон запущен
automations-start-daemon = Запустить демон
automations-resume-all = Возобновить все
automations-pause-all = Приостановить все
# Факты после имени хоста, соединённые через " · ".
automations-daemon-version = демон { $version }
# $duration — сколько демон уже работает, например 2h 04m.
automations-daemon-uptime = работает { $duration }
automations-daemon-stopped = sheprd-automate { $version } · демон не запущен
automations-all-paused = приостановлено

# Хост в списке рядом со страницей.
automations-host-missing = Не установлен
automations-host-unreachable = Недоступен
automations-host-daemon-down = Демон не запущен
automations-host-update = Обновить
# $schedule — расписание скрипта словами демона; $tokens — краткое число.
automations-row-detail = { $schedule } · { $tokens } токенов сегодня

# Состояние скрипта рядом с его расписанием. $reason и $why — слова самого
# демона.
automations-no-trigger = Нет триггера
automations-running = Выполняется
automations-awaiting = { $reason } · ждёт подтверждения
automations-awaiting-new = Новый или изменённый · ждёт подтверждения
automations-invalid = Не загружается
automations-paused = Приостановлено
automations-disabled = Отключено
automations-failed = Ошибка: { $why }
automations-failed-unfinished = Ошибка: запуск не завершился
# $when — время или дата, например 03:00 или Wed 03:00.
automations-next = Далее { $when }
automations-runs-when-started = Запускается при старте
# $elapsed — сколько длится запуск, например 12m04s.
automations-progress-step = Шаг { $step }/{ $steps } · { $elapsed }
automations-progress-starting = Запуск · { $elapsed }
# Как прошёл запуск, кратко: "Wed 03:00 ✓ 41m". $when — время или дата;
# $mark — ✓, ✕, – или …; $took — длительность.
automations-result = { $when } { $mark } { $took }
automations-result-running = { $when } { $mark }
# Факты завершённого запуска, соединённые через " · ".
automations-agents = { $count ->
    [one] { $count } агент
    [few] { $count } агента
   *[other] { $count } агентов
}
# $tokens — краткое число, например 340k.
automations-tokens = { $tokens } токенов
automations-interrupted = прервано
# Лимиты скрипта. $tokens — краткое число; $time — длительность, например 1h 00m.
automations-caps = Лимиты: { $agents ->
    [one] { $agents } агент
   *[other] агентов: { $agents }
} на запуск · { $tokens } токенов в день · { $time } на запуск

# Что говорит кнопка, пока хост выполняет действие.
automations-doing-approve = Подтверждение…
automations-doing-pause = Приостановка…
automations-doing-resume = Возобновление…
automations-doing-run = Запуск…
automations-doing-start = Запуск демона…
automations-doing-stop = Остановка…
# Команда, которая не удалась на хосте. $error объясняет причину.
automations-action-failed = { $host }: { $error }

# Хронология.
automations-group-needs-you = Требует вас
automations-group-now = Сейчас
automations-group-next = Далее
automations-group-today = Сегодня
automations-group-yesterday = Вчера
automations-group-this-week = На этой неделе
automations-group-older = Ранее
automations-all-hosts = Все хосты
automations-recent-count = { $count ->
    [one] { $count } недавний запуск
    [few] { $count } недавних запуска
   *[other] { $count } недавних запусков
}
automations-timeline-empty = Ничего не выполнялось, и ничего не запланировано.
automations-older-runs = Каждый хост хранит последние { $count } запусков; более старые доступны в `sheprd-automate runs` на хосте.
automations-review-reason = { $why } · проверьте и подтвердите
automations-review-new = Новый или изменённый · проверьте и подтвердите
automations-review = Проверить

# Страницы скрипта и запуска.
automations-page-gone = Этого скрипта нет в последнем прочитанном состоянии хоста.
automations-run-number = Запуск #{ $run }
automations-earlier-lines = { $count ->
    [one] … { $count } предыдущая строка
    [few] … { $count } предыдущих строки
   *[other] … { $count } предыдущих строк
}
automations-plan = План
automations-no-plan = Хост не смог спланировать этот скрипт.
automations-recent-runs = Недавние запуски
# $tokens — краткое число, например 1.2M.
automations-tokens-days = Токены за последние { $days } дн. · { $tokens }
automations-review-approve = Проверить и подтвердить
automations-run-now = Запустить сейчас
automations-stop-run = Остановить запуск
automations-pause = Приостановить
automations-resume = Возобновить
automations-no-runs = Среди недавних запусков хоста ничего нет.
automations-reading-run = Чтение запуска…
automations-hide-log = Скрыть журнал
automations-full-log = Полный журнал
automations-no-step = Ни один шаг не начался.
automations-usage = Использование
automations-usage-tokens = Токены
automations-usage-cpu = CPU
automations-usage-memory = Пиковая память
automations-usage-agents = Агенты
automations-unknown = неизвестно
# Строка шага. $summary — от демона; $took — длительность, например 41s.
automations-step = { $summary } · { $took }
automations-step-exit = { $summary } · { $took } · код выхода { $code }
automations-open-pane = Открыть панель
# $worktree — путь checkout на хосте.
automations-worktree = Рабочее дерево { $worktree }
automations-reading-log = Чтение журнала…
automations-log-truncated = Конец длинного журнала; остальное хост хранит.
# Факты запуска, соединённые через " · ". $when — время или дата.
automations-run-started = Запущено { $when } { $why ->
    [schedule] по расписанию
    [late] с опозданием, после простоя демона
    [commit] по новому коммиту
    [pull-request] когда изменилось состояние pull request
   *[manual] вручную
}
automations-run-trigger = триггер { $name }
automations-run-took = заняло { $duration }
automations-run-running = выполняется { $duration }

# Сколько осталось до срабатывания, в группе «Далее» хронологии.
automations-in-now = сейчас
automations-in-minutes = через { $minutes } мин
automations-in-hours = { $minutes ->
    [0] через { $hours } ч
   *[other] через { $hours } ч { $minutes } мин
}
# Длительность в двух крупнейших единицах: 3s, 12m04s, 2h 04m, 4 d. $seconds
# и $minutes после более крупной единицы состоят из двух цифр.
automations-span-seconds = { $seconds }s
automations-span-minutes = { $minutes }m{ $seconds }s
automations-span-hours = { $hours }h { $minutes }m
automations-span-days = { $days } д

# Размер в байтах. $value — число, например 3.1.
automations-size = { $unit ->
    [b] { $value } B
    [kb] { $value } KB
    [mb] { $value } MB
    [gb] { $value } GB
   *[tb] { $value } TB
}

# Уведомления.
automations-notify-failed = { $name }: ошибка на { $host }
automations-notify-unfinished = запуск не завершился
automations-notify-approval = { $name } ждёт подтверждения на { $host }
automations-notify-approval-body = Проверьте его план в «Автоматизациях», прежде чем он запустится.

# Подтверждение скрипта.
automations-approve-title = Подтвердить { $name } на { $host }?
automations-approve-note = После подтверждения скрипт будет выполняться по расписанию ровно с этим содержимым. Любое изменение файла потребует подтверждения заново.
automations-approve-host = Хост: { $host }
# $path — путь скрипта на хосте.
automations-approve-file = Файл: { $path }
# $hash — SHA-256 скрипта.
automations-approve-content = Содержимое: sha256 { $hash }
automations-approve-no-plan = Хост не сообщил план для этого скрипта, поэтому проверять нечего и подтвердить его здесь нельзя. Проверьте его командой `sheprd-automate check` на хосте.
automations-approve-confirm = Подтвердить на { $host }
automations-cancel = Отмена
automations-close = Закрыть

# Установка или обновление sheprd-automate на хосте.
automations-enable-title = Включить автоматизации на { $host }?
automations-update-title = Обновить автоматизации на { $host }?
automations-enable-note = За пределами вашей домашней папки на хосте ничего не записывается, и ничего не выполняется от root.
automations-enable-checking = Проверка платформы хоста…
automations-enable-installing = Копирование и запуск sheprd-automate…
# $platform — система и процессор, например linux-x86_64; $size — размер,
# например 3.1 MB; $hash — начало SHA-256 сборки.
automations-enable-copies = Копирует sheprd-automate { $version } для { $platform } ({ $size }, sha256 { $hash }…) из этого приложения.
# $program — имя команды, sheprd-automate.
automations-enable-into = В ~/.local/share/herdr-automate/bin/{ $version }/herdr-automate со ссылкой из ~/.local/bin/{ $program }.
automations-enable-then-update = Затем, если автоматизации не выполняются, останавливает демон (`sheprd-automate shutdown`) и запускает новый (`sheprd-automate start`). Если что-то выполняется, обновление на этом останавливается: повторите после завершения.
automations-enable-then-install = Затем устанавливает пользовательскую службу командой `sheprd-automate install-service` (пользовательский юнит systemd на Linux, агент launchd на macOS) и запускает демон.
automations-enable-confirm = Включить на { $host }
automations-update-confirm = Обновить на { $host }
# После установки. $message — слова sheprd-automate, оставлены как есть.
automations-enabled = Автоматизации включены для { $host }.
automations-enabled-said = { $host }: { $message }

# Межхостовая личная синхронизация, подтверждение на нескольких хостах и droplets.
automations-sync-to-hosts = Синхронизировать на хосты
automations-sync-done = { $name } синхронизирован на { $count ->
    [one] { $count } удалённый хост
    [few] { $count } удалённых хоста
   *[other] { $count } удалённых хостов
}.
automations-sync-partial = { $name } синхронизирован на { $ok } хост(ов); не удалось: { $failed }.
automations-sync-none = Ни на одном подключённом удалённом хосте sheprd-automate не готов.
automations-approve-also-on = Также подтвердить одинаковый скрипт на:
automations-pin-droplet = Закрепить droplet
automations-unpin-droplet = Закреплено
automations-droplets-heading = Droplets
automations-droplets-drop-hint = Перетащите, чтобы запустить
automations-droplets-click-hint = Нажмите или перетащите
automations-droplets-none-compatible = Ни одна подтверждённая автоматизация не принимает эти элементы.
automations-droplets-release-to-run = Отпустите, чтобы запустить
automations-droplets-drop-to-run = Перетащите, чтобы запустить в { $target }
automations-droplets-pick-one = Перетащите на одну из перечисленных автоматизаций.
automations-droplets-files = { $count ->
    [one] { $count } файл
    [few] { $count } файла
   *[other] { $count } файлов
}
automations-palette-prefix = Автоматизация: { $name }
automations-menu-section = Автоматизации

automations-sample-approve-and-merge-name = Одобрить и слить
automations-sample-approve-and-merge-category = Запросы на слияние
automations-sample-approve-and-merge-schedule = из чата
automations-sample-approve-and-merge-description = Запускается из «Автоматизации» под + в чате, чтобы одобрить pull request этого чата в текущем виде. Сама следит за CI, Greptile и конфликтами слияния, перезапускает джобы, упавшие из-за сети, просит Greptile о ревью, решает закрытые обсуждения и сливает, как только всё прошло на одном коммите. Агенту PR отправляется запрос только когда есть что исправить, а логи падений и замечания уже в запросе. Останавливается и сообщает вам, если открыто ревью человека, кто-то другой пушит или агенту нужны вы.
