# Боковая панель рядом с терминалами: её заголовки, строки, подвал и компактная рейка.
# Названия пространств, веток, агентов и устройств задаются пользователем и демоном и не переводятся.

# Заголовки списков. В английском строчные; макет с заглавными буквами сам делает первую заглавной.
sidebar-header-spaces = пространства
sidebar-header-devices = устройства
sidebar-header-agents = агенты
# Как программа чтения с экрана называет каждый список.
sidebar-label = Боковая панель
sidebar-workspaces-label = Рабочие пространства
sidebar-devices-label = Устройства
sidebar-agents-label = Агенты
# После имени приостановленного устройства: оно в списке, но не подключено.
sidebar-host-paused = на паузе
# Кнопка в заголовке, сворачивающая все хосты или разворачивающая их, когда все свёрнуты.
sidebar-collapse-all-hosts = Свернуть все хосты
sidebar-expand-all-hosts = Развернуть все хосты
# Кнопка в заголовке, ставящая на паузу все сохранённые удалённые хосты (кроме локального) или возобновляющая их.
sidebar-pause-all-but-local = Приостановить все, кроме локального
sidebar-resume-all-remote = Возобновить все удалённые хосты
# Показывается вместо списка агентов, когда он пуст.
sidebar-no-agents = нет агентов
sidebar-no-matching-agents = нет подходящих агентов

# Кнопки в нижней части, строчными как заголовки, и их подписи для скринридера и подсказок.
sidebar-new = новое
sidebar-new-workspace = Новое рабочее пространство
sidebar-menu = меню
sidebar-menu-label = Меню

# Сортировка в заголовке агентов: по пространствам или сначала требующие внимания.
sidebar-sort-grouped = по группам
sidebar-sort-priority = по приоритету
# Название кнопки сортировки для скринридера; $sort — одно из значений выше.
sidebar-agents-sort = Сортировка агентов: { $sort }
# Представление агентов от плагина, которое само называет себя; $view — имя плагина.
sidebar-agents-view = Агенты: { $view }

# Статус агента или пространства в тексте состояния строки.
# В оригинале строчными, как в терминальном клиенте.
sidebar-status-working = работает
sidebar-status-blocked = ждёт
sidebar-status-done = готово
sidebar-status-idle = простаивает
sidebar-status-closed = закрыто
sidebar-status-unknown = неизвестно

# Короткое слово в конце строки чата.
# Как давно чат ответил.
sidebar-word-age-days = { $count }д
sidebar-word-age-hours = { $count }ч
sidebar-word-failed = Ошибка
sidebar-word-hours = { $hours }ч { $minutes }м
sidebar-word-minutes = { $count }м
sidebar-word-now = сейчас
sidebar-word-permission = Разрешение
sidebar-word-question = Вопрос
sidebar-word-running = { $count } выполняется
sidebar-word-sign-in = Войти
sidebar-word-starting = Запуск
# Ход, начавшийся меньше минуты назад.
sidebar-word-under-minute = <1м

# Разделитель частей имени строки для программы чтения с экрана.
sidebar-spoken-separator = {", "}
sidebar-spoken-linked-worktree = связанное рабочее дерево
sidebar-spoken-closed-folder = закрытая папка
# Что скринридер добавляет для пространства на основной копии, разделяемой с другим, и когда агенты работают в обоих сразу.
sidebar-spoken-shared-checkout = использует общую рабочую копию
sidebar-spoken-shared-checkout-contended = использует общую рабочую копию с работающим агентом
sidebar-spoken-connected = подключено
sidebar-spoken-disconnected = отключено
# Сколько агентов устройства работает; $count выглядит как «2/5».
sidebar-spoken-working = { $count } работает

# Подсказки компактной рейки. Каждая оборачивает предыдущую: имя агента или пространства $name, место, статус и устройство.
sidebar-rail-in = { $name } в { $place }
sidebar-rail-status = { $text } ({ $status })
sidebar-rail-host = { $host }: { $text }
# Буква устройства, чьи строки свёрнуты; $host — его имя.
sidebar-rail-collapsed = { $host } (свёрнуто)

# Подсказка на метке перед именем устройства: где оно работает и как к нему подключаться.
# $provider — имя облачного провайдера. $noun — ключ типа машины; переводите варианты, не ключи.
sidebar-origin-local = Этот компьютер
sidebar-origin-ssh = SSH-хост
sidebar-origin-tailscale = Хост Tailscale по SSH
sidebar-origin-relay = Relay-хост по SSH
sidebar-origin-wsl = Дистрибутив WSL
sidebar-origin-cloud = { $provider } { $noun ->
        [VM] ВМ
        [container] контейнер
        [sandbox] песочница
        [sprite] спрайт
        [workspace] рабочее пространство
       *[machine] машина
    }
sidebar-origin-cloud-ssh = { $provider } { $noun ->
        [VM] ВМ
        [container] контейнер
        [sandbox] песочница
        [sprite] спрайт
        [workspace] рабочее пространство
       *[machine] машина
    } по SSH

# $error — почему демон отклонил изменение порядка рабочих пространств.
sidebar-workspace-move-not-sent = Перемещение пространства не отправлено: { $error }

# Значок на собственной рабочей копии репозитория, первой карточке группы в макете Orca.
sidebar-primary = основная
sidebar-spoken-muted = уведомления отключены
# Значок строки вместо номера PR: у ветки есть коммиты, но нет pull request. Делайте коротким, как «#123».
sidebar-pull-request-unopened = +PR
# Номер pull request в стеке и его уровень: $position из $size снизу вверх.
sidebar-pull-request-stacked = { $number } { $position }/{ $size }

# Фильтр группы координатора в заголовке агентов; при выборе подменяется именем группы.
sidebar-group-all = все группы
# Название этой кнопки для скринридера; $group — отображаемая метка.
sidebar-agents-group = Группа агентов: { $group }
# Название строки координатора для скринридера; $row — его обычное имя.
sidebar-coordinator-row = Координатор: { $row }
# Кликабельная строка под строкой пространства, показывающая задачу или PR-источник;
# $identifier — номер или ID (например «#377»), $title — заголовок.
sidebar-origin-created-from = Создано из { $identifier }: { $title }
sidebar-origin-created-from-id = Создано из { $identifier }

# Подсказка при наведении на значок ссылки у пространства в основной копии, уже используемой другим пространством.
sidebar-shared-checkout-hint = Это рабочее пространство делит файлы и ветку с { $workspace }. Нажмите правой кнопкой, чтобы создать отдельное рабочее дерево.
# То же самое, когда агенты работают одновременно в этом и другом пространстве.
sidebar-shared-checkout-contended-hint = Агенты работают здесь и в { $workspace } одновременно в одной папке: их изменения могут перезаписать друг друга. Нажмите правой кнопкой, чтобы создать отдельное рабочее дерево.
sidebar-agent-watching = { $count ->
    [one] За этой общей сессией наблюдает { $count } гость
    [few] За этой общей сессией наблюдают { $count } гостя
   *[other] За этой общей сессией наблюдают { $count } гостей
}

# Подсказка при наведении на значок замка у пространства только для чтения из приложения Herdr.
sidebar-herdr-app-read-only-hint = Принадлежит приложению Herdr (только чтение). Новые вкладки и области открываются там.
# Переключатель в заголовке пространств между объединением проектов по хостам и группировкой по хосту.
sidebar-merge-hosts-merged = Объединённо
sidebar-merge-hosts-by-host = По хостам
sidebar-merge-hosts-merged-hint = Уникальные проекты показаны с группировкой по хостам (нажмите, чтобы скрыть заголовки хостов)
sidebar-merge-hosts-by-host-hint = Группировка по хостам (нажмите для объединения по проектам)

# Индикатор в статусе строки пространства, пока чат в нём запускает монитор.
sidebar-monitors-running = { $count ->
    [one] Работает { $count } монитор
    [few] Работают { $count } монитора
   *[other] Работают { $count } мониторов
}

# Строка в конце группы репозитория, сворачивающая неиспользуемые неделю рабочие деревья.
sidebar-older-worktrees = { $count ->
    [one] { $count } старое рабочее дерево
    [few] { $count } старых рабочих дерева
   *[other] { $count } старых рабочих деревьев
}

sidebar-origin-lan = Хост в локальной сети по SSH
sidebar-origin-route = Маршрут: { $route }
sidebar-merge-hosts-hide-host = Скрыть хост
sidebar-merge-hosts-hide-host-hint = Все рабочие деревья показаны прямо под проектом, без заголовков хостов (нажмите, чтобы группировать по хостам)
sidebar-view-section = ВИД БОКОВОЙ ПАНЕЛИ
sidebar-view-workspaces-desc = Все хосты, репозитории и рабочие деревья
sidebar-view-project-groups = Группы проектов
sidebar-view-project-groups-desc = Свои папки и агенты на несколько репозиториев
sidebar-view-switch-tooltip = Переключить вид боковой панели или группировку по хостам
sidebar-host-grouping-section = ГРУППИРОВКА ПО ХОСТАМ
sidebar-host-grouping-by-host-desc = Сгруппировано под каждым устройством
sidebar-host-grouping-merged = По проектам
sidebar-host-grouping-merged-desc = Один и тот же репозиторий объединён со всех хостов
sidebar-host-grouping-hide-host = Скрыть заголовки хостов
sidebar-host-grouping-hide-host-desc = Плоский список рабочих деревьев прямо под репозиториями
sidebar-project-group-new = Новая группа проектов
sidebar-project-group-placeholder = Имя группы
sidebar-project-group-remove = Удалить группу
sidebar-project-group-cancel = Отмена
sidebar-project-group-ungrouped = Без группы
sidebar-project-group-empty = Групп проектов пока нет. Нажмите +, чтобы объединить репозитории.
sidebar-groups-by-repository = По репозиториям
sidebar-group-folded = { $group }, свёрнута
