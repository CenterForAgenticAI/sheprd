# Меню сохранённого устройства из заголовка хоста в боковой панели и его
# страницы: переименование, удаление, проброс порта и тема терминала.

host-menu-rename = Переименовать…
host-menu-route = Подключение…
# Переключатель: устройство использует клавиши, привязанные на сервере Herdr.
host-menu-mute = Отключить уведомления
# Подсказка на переключателе питания в заголовке, когда устройство активно.
host-menu-pause = Приостановить устройство
# Подсказка на переключателе питания в заголовке, когда устройство приостановлено.
host-menu-resume = Возобновить устройство
# Подзаголовок под именем устройства в шапке листа, когда оно приостановлено.
host-menu-paused-subtitle = Приостановлено · не подключено
# Значок в строке «Подключение», когда устройство приостановлено.
host-menu-paused-badge = Приостановлено
# Переключатель в меню Local: приостанавливает все сохранённые удалённые
# устройства (оставляя этот компьютер подключённым) или возобновляет их все,
# если все уже приостановлены.
host-menu-pause-others = Приостановить все, кроме локального
host-menu-server-keybindings = Использовать привязки клавиш сервера
host-menu-forward-port = Пробросить порт…
host-menu-theme = Тема терминала…
host-menu-remove = Удалить устройство…
host-menu-cloud-settings = Настройки облачного устройства…
host-menu-run-setup = Запустить скрипт настройки
# Устанавливает herdr-core, терминальный сервер Herdr 2, на устройство.
host-menu-install-core = Установить Herdr 2
host-menu-local-keybindings = Используются локальные привязки клавиш: { $error }
# $device — имя устройства.
# Почему запланированная пауза не была записана: устройство тем временем удалили.
host-menu-pause-gone = Устройство больше не сохранено
host-menu-pause-failed = Не удалось приостановить или возобновить { $device }: { $error }
host-menu-remove-failed = Не удалось удалить { $device }: { $error }
host-menu-github-left = { $device } удалено, но не удалось удалить его вход GitHub: { $error }

# Удаление устройства. $device — его имя, $target — SSH-цель или машина,
# $session — сессия Herdr.
host-menu-remove-title = Удалить устройство
host-menu-remove-ssh-note = Удалить { $device } ({ $target } · { $session }) с этого компьютера? Herdr продолжит работать на этом хосте.
# $provider — облачный провайдер, например Azure; $machine — как он называет
# машину, например VM или workspace.
host-menu-remove-cloud-note = Удалить { $device } ({ $target }) с этого компьютера? Сама { $machine } { $provider } останется как есть.
host-menu-remove-github = Также удалить его вход GitHub с этого компьютера
host-menu-cancel = Отмена
host-menu-remove-submit = Удалить

host-menu-rename-title = Переименовать устройство
host-menu-close = Закрыть
host-menu-rename-name = Имя
host-menu-rename-submit = Переименовать
host-menu-renaming = Переименование…

# Удаление облачного устройства у провайдера. $machine — как провайдер
# называет машину, например VM или workspace.
host-menu-delete-checking = Проверка…
host-menu-delete-anyway = Всё равно удалить
host-menu-delete = Удалить { $machine }
host-menu-unsynced-checking = Проверка { $machine } на наличие неотправленной работы…
host-menu-unsynced-failed = Не удалось проверить { $machine } на наличие неотправленной работы. Всё, что на ней есть, будет удалено вместе с ней.
host-menu-unsynced-found = Работа на этой { $machine } никуда не отправлена:
# Одна рабочая копия с неотправленной работой: её путь, затем содержимое.
host-menu-unsynced-changed = { $path } ({ $changed ->
        [one] { $changed } изменённый файл
       *[other] изменённых файлов: { $changed }
    })
host-menu-unsynced-unpushed = { $path } ({ $unpushed ->
        [one] { $unpushed } неотправленный коммит
       *[other] неотправленных коммитов: { $unpushed }
    })
host-menu-unsynced-both = { $path } ({ $changed ->
        [one] { $changed } изменённый файл
       *[other] изменённых файлов: { $changed }
    }, { $unpushed ->
        [one] { $unpushed } неотправленный коммит
       *[other] неотправленных коммитов: { $unpushed }
    })
host-menu-unsynced-more = и ещё { $count }
host-menu-unsynced-advice = Отправьте это или перенесите через Teleport на другое устройство перед удалением.
# $device — имя устройства, $target — его машина, $provider — облачный
# провайдер, $leftovers — что ещё провайдер удалит вместе с ней.
host-menu-delete-note = Удалить { $machine } { $device } ({ $target }) у { $provider }{ $leftovers } и убрать её с этого компьютера? Её файлы не сохранятся, и это нельзя отменить.
host-menu-remove-only = Только убрать из Sheprd

# Проброшенные порты устройства под строками меню и диалог проброса порта.
host-menu-forwards = Проброшенные порты
host-menu-forward-connecting = подключение…
host-menu-forward-ended = завершено
host-menu-forward-open = Открыть
host-menu-forward-dismiss = Скрыть
host-menu-forward-stop = Остановить
host-menu-forward-title = Пробросить порт
host-menu-forward-close = Закрыть
host-menu-forward-intro = Получите доступ к порту, который слушает программа на { $device }, с этого компьютера по SSH. Проброс будет работать, пока вы его не остановите.
host-menu-forward-remote-port = Удалённый порт
host-menu-forward-submit = Пробросить

# Выбор темы терминала устройства. $device — имя устройства.
host-menu-theme-title = Тема терминала · { $device }
host-menu-theme-close = Закрыть
host-menu-theme-search = Поиск тем...
# Строка, которая убирает собственную тему устройства в пользу темы приложения.
host-menu-theme-same-as-app = Как в приложении
# Отмечает тему, которую устройство использует сейчас.
host-menu-theme-current = Текущая
host-menu-theme-hover-hint = Меняется только терминал этого устройства. Наведите для предпросмотра; Enter или клик — сохранить.
host-menu-theme-select-hint = Меняется только терминал этого устройства; выберите устройство, чтобы посмотреть предпросмотр.

# Выбор маршрута транспорта и метки задержки для SSH-хостов.
host-menu-header-route = { $route } · { $target }
host-menu-header-route-session = { $route } · { $target } · { $session }
host-menu-route-title = Подключение · { $device }
host-menu-route-auto = Авто (локально, через ретранслятор, Tailscale)
host-menu-route-using = Используется { $route }
host-menu-route-active = Активный
host-menu-route-recheck = Проверить снова
host-menu-route-probing = Проверка…
host-menu-route-busy = Занят
host-menu-route-offline = Не в сети
host-menu-route-unknown = —
host-menu-route-kind-lan = Локальная сеть
host-menu-route-kind-tailscale = Tailscale
host-menu-route-kind-ssh = SSH
host-menu-route-kind-relay = Реле
host-menu-route-kind-relay-region = Реле ({ $region })
host-menu-route-ping = { $ms } мс
host-menu-route-badge-ping = { $route } · { $ms } мс
