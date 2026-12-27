# Подвал устройств в боковой панели и список устройств, который он открывает.

# Показывается там, где «Добавить устройство» открыть нельзя.
devices-unavailable-socket = Настройка устройств недоступна при явно указанном сокете.
devices-unavailable-development = Настройка устройств недоступна с каталогом разработки.
# Кнопка настроек в подвале и клавиша, которая открывает настройки.
devices-settings = Настройки
devices-settings-shortcut = Настройки ({ $shortcut })
devices-all = Все устройства
# Сколько устройств перечислено в боковой панели, когда выбрано несколько.
devices-picked = Устройств: { $count }
# Как экранный диктор называет кнопку списка. $device — имя выбранного
# устройства или "All Devices".
devices-picker-connected = Устройства: { $device }, подключено
devices-picker-disconnected = Устройства: { $device }, не подключено
devices-hosts = { $count ->
        [one] { $count } хост
        [few] { $count } хоста
       *[other] { $count } хостов
    }
# Заголовок списка.
devices-heading = УСТРОЙСТВА И СЕССИИ
devices-multi-select-macos = ⌘-клик для нескольких
devices-multi-select = Ctrl-клик для нескольких
devices-all-detail = { $count ->
        [one] { $count } устройство · подключено { $connected }
        [few] { $count } устройства · подключено { $connected }
       *[other] { $count } устройств · подключено { $connected }
    }
devices-this-device = Это устройство
# Сведения в строке устройства: где оно, затем состояние, например online.
devices-row-detail = { $place } · { $state }
devices-add = Добавить устройство…
# Слово перед именем сессии на чипе, который разворачивает сессии устройства.
devices-session-chip = Сессия
# Как называется чип и что он говорит при наведении. $device — имя устройства.
devices-sessions-toggle = Сессии на { $device }
# То же для устройства, на котором открыто это окно, чьи сессии открывает $shortcut.
devices-sessions-toggle-shortcut = Сессии на { $device } ({ $shortcut })
# Заголовок над облачными машинами, которые ещё создаются.
devices-adding = ДОБАВЛЕНИЕ

# Карточка активности над списком: агенты за последние два часа.
devices-activity-heading = АКТИВНОСТЬ АГЕНТОВ · 2 Ч
# Открывает обзор устройств.
devices-activity-overview = Обзор
devices-activity-working = работают: { $count }
devices-activity-blocked = заблокировано: { $count }
