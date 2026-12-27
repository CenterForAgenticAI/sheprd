# Обзор устройств: вкладка со всеми агентами и нагрузкой устройств,
# активностью за последние два часа и поиском по дереву устройств в боковой
# панели. Имена устройств, хостов и агентов показываются как есть.

devices-overview-title = Обзор устройств
devices-overview-summary = { $devices ->
        [one] { $devices } устройство
       *[other] устройств: { $devices }
    } · { $agents ->
        [one] { $agents } агент
       *[other] агентов: { $agents }
    }
devices-overview-add-device = Добавить устройство
devices-overview-search = Поиск устройств, агентов, рабочих пространств
devices-overview-tree-search = Поиск устройств и агентов
devices-overview-no-workspace = Сначала откройте рабочее пространство
devices-overview-too-many-tabs = Открыто слишком много вкладок

# Итоги по всем устройствам.
devices-overview-working = Работают
devices-overview-working-of = из агентов: { $total }
devices-overview-blocked = Заблокированы
devices-overview-waiting = ждут вас
devices-overview-idle-or-done = Простаивают или готовы
devices-overview-ready = готовы к работе
devices-overview-online = Устройства онлайн
devices-overview-all-reachable = все доступны
devices-overview-not-connected = не подключено: { $count }

# Легенда состояний агентов.
devices-overview-legend-working = Работает
devices-overview-legend-blocked = Заблокирован
devices-overview-legend-done = Готово
devices-overview-legend-idle = Простаивает

# График активности.
devices-overview-activity = Активность агентов
devices-overview-last-hours = за последние 2 ч
devices-overview-working-now = работают сейчас
devices-overview-peak = пик { $peak } за 2 ч
devices-overview-hide-devices = Скрыть устройства
devices-overview-view-devices = Все устройства
devices-overview-axis-two-hours = 2 ч назад
devices-overview-axis-hour = 1 ч назад
devices-overview-axis-now = сейчас
# Дорожка устройства: работающие сейчас агенты из всех его агентов.
devices-overview-lane-now = { $working }/{ $total } сейчас
devices-overview-lane-connecting = подключение
devices-overview-lane-offline = оффлайн
devices-overview-lane-disabled = отключено

# Таблица устройств.
devices-overview-devices = Устройства
devices-overview-column-device = Устройство
devices-overview-column-agents = Агенты
devices-overview-column-cpu = CPU
devices-overview-column-memory = Память
devices-overview-column-gpu = GPU
devices-overview-column-vram = VRAM
devices-overview-column-disk = Свободно на диске
devices-overview-column-uptime = Время работы
devices-overview-offline = Оффлайн
devices-overview-connecting = Подключение
devices-overview-disabled = Отключено
devices-overview-no-agents = Нет агентов
devices-overview-agents-working = работают { $working }/{ $total }
devices-overview-agents-blocked = заблокировано: { $count }
devices-overview-no-match = Ни одно устройство, агент или рабочее пространство не соответствует поиску.
devices-overview-device-no-agents = На этом устройстве нет агентов.
devices-overview-device-unknown = Не подключено, поэтому его агенты неизвестны.
# Как достигается устройство, под его именем: $name — имя сессии Herdr,
# $target — SSH-назначение, $distro — WSL-дистрибутив.
devices-overview-this-machine = эта машина
devices-overview-session = сессия { $name }
devices-overview-ssh = ssh { $target }
devices-overview-wsl = WSL · { $distro }
# Вымышленный хост демо Sheprd: $host — его имя.
devices-overview-demo = демо · { $host }

# Выбор того, как показывать устройства, и карта хостов: этот компьютер,
# каждый способ добраться до других устройств и сами устройства.
devices-overview-view-table = Таблица
devices-overview-view-map = Карта
devices-overview-map-this = Этот компьютер
devices-overview-map-route-local = Локальные сессии
devices-overview-map-route-ssh = SSH
devices-overview-map-route-relay = Релеи
devices-overview-map-route-wsl = WSL
devices-overview-map-route-cloud = Облако
devices-overview-map-route-count = { $count ->
    [one] { $count } устройство
    [few] { $count } устройства
   *[other] { $count } устройств
}
devices-overview-map-too-big = Слишком много устройств, чтобы нарисовать карту.

devices-overview-tab-overview = Обзор
devices-overview-tab-network = Сеть
devices-overview-tab-pairing = Сопряжение и парк
devices-overview-net-legend-direct = Напрямую
devices-overview-net-legend-relay = Туннель реле
devices-overview-net-legend-fleet = Связь парка
devices-overview-net-legend-standby = Резерв
devices-overview-net-toggle-fleet = Связи парка
devices-overview-net-toggle-standby = Резервные реле
devices-overview-net-local-gateway = Локальный шлюз
devices-overview-net-local-fleet = Локальный шлюз · парк #{ $id }
devices-overview-net-local-shared = Общий хост · парк #{ $id }
devices-overview-net-badge-anchor = Якорь
devices-overview-net-badge-fleet = Парк
devices-overview-net-badge-shared = Общий
devices-overview-net-badge-agent = Агент ретрансляции
devices-overview-net-badge-private = Приватный
devices-overview-net-badge-public = Публичный
devices-overview-net-status-online = В сети
devices-overview-net-fleet-member = Участник парка
devices-overview-net-fleet-following = Парк · синхронизация
devices-overview-net-fleet-follower = Парк · следует за этим компьютером
devices-overview-net-fleet-tunneled = Парк · синхронизация через туннель
devices-overview-net-fleet-synced-via = Парк · синхронизация через { $relay }
devices-overview-net-relay-agent = sheprd-relay-agent
devices-overview-net-grants = { $count ->
    [one] Доступ предоставлен { $count } компьютеру
    [few] Доступ предоставлен { $count } компьютерам
    [many] Доступ предоставлен { $count } компьютерам
   *[other] Доступ предоставлен { $count } компьютерам
}
devices-overview-net-route-local = Локально
devices-overview-net-route-direct = SSH напрямую
devices-overview-net-route-wsl = WSL
devices-overview-net-route-cloud = Облако
devices-overview-net-route-relay = Реле
devices-overview-net-route-via = через { $relay }
devices-overview-net-relay-listening = Слушает
devices-overview-net-relay-listening-ms = Слушает · { $ms } мс
devices-overview-net-relay-standby = В резерве
devices-overview-net-relay-failed = Ошибка
devices-overview-net-relay-off = Неактивно
devices-overview-net-relay-detail = { $endpoint } · { $count ->
    [one] { $count } хост
    [few] { $count } хоста
    [many] { $count } хостов
   *[other] { $count } хостов
}
devices-overview-net-insp-relay = { $endpoint } · { $status } · { $count ->
    [one] { $count } хост
    [few] { $count } хоста
    [many] { $count } хостов
   *[other] { $count } хостов
}
devices-overview-net-join = { $first } · { $second }
devices-overview-net-ms = { $ms } мс
devices-overview-net-phone-connected = Подключён
devices-overview-net-phone-paired = Сопряжён
devices-overview-net-phone-via = Сопряжён через { $computer }
devices-overview-net-phone-direct = Сопряжён с этим компьютером
devices-overview-net-insp-this = { $relays ->
    [one] { $relays } реле слушает
    [few] { $relays } реле слушают
    [many] { $relays } реле слушают
   *[other] { $relays } реле слушают
} · работает { $working }/{ $total }
devices-overview-net-action-pair = Сопрячь устройство
devices-overview-net-action-fleet-settings = Настройки парка
devices-overview-net-action-relay-settings = Управление реле
devices-overview-net-action-remote-settings = Настройки удалённого доступа
devices-overview-net-action-open-host = Открыть хост
devices-overview-net-hosts-heading = Парк и подключённые хосты
devices-overview-net-relays-heading = Реле Sheprd
devices-overview-net-phones-heading = Сопряжённые телефоны
devices-overview-net-click-to-trace = Нажмите на узел или хост, чтобы проследить путь
devices-overview-net-no-hosts = Удалённые хосты ещё не подключены.
devices-overview-net-no-relays = Реле Sheprd ещё не настроены.
devices-overview-net-join-waiting = { $name } хочет присоединиться к вашему парку
devices-overview-net-join-review-hint = Проверьте и подтвердите допуск в «Настройки > Парк».
devices-overview-net-join-review = Проверить в разделе «Парк»
devices-overview-net-fleet-active = Парк #{ $id }
devices-overview-net-fleet-shared-host = Общий с парком #{ $id }
devices-overview-net-fleet-none = Ещё не в парке
devices-overview-net-fleet-none-desc = Создайте или присоединитесь к парку в «Настройки > Парк», чтобы делиться хостами и синхронизироваться между устройствами.
devices-overview-net-fleet-summary = { $members ->
    [one] { $members } участник
    [few] { $members } участника
    [many] { $members } участников
   *[other] { $members } участников
} · { $online } в сети · { $relays ->
    [one] { $relays } реле слушает
    [few] { $relays } реле слушают
    [many] { $relays } реле слушают
   *[other] { $relays } реле слушают
}
devices-overview-net-pair-phone-title = Сопрячь телефон
devices-overview-net-pair-phone-desc = Показать QR-код для сопряжения iOS или Android с этим компьютером.
devices-overview-net-configure-relays-title = Настроить реле Sheprd
devices-overview-net-configure-relays-desc = Добавьте публичные или приватные реле для сквозных зашифрованных туннелей.
