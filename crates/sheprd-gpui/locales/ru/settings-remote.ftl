# Настройки > Удалённое управление: переключатель демона и способ его работы,
# сопряжение телефона и сопряжённые устройства. А также переключатель истории
# панели, который Настройки сохраняют на каждом SSH-хосте.

settings-remote-health-updating = Обновление службы…
settings-remote-health-off = Выкл. При включении устанавливается пользовательская служба, которая отдаёт ваши чаты по HTTPS в вашей сети, через Tailscale, когда он работает, и через relay, как только вы добавите его в разделе «Relay».
settings-remote-health-starting = Запуск…
settings-remote-health-running = Работает на порту { $port } · { $devices ->
        [one] { $devices } устройство
       *[other] устройств: { $devices }
    }, подключено: { $connected }
settings-remote-health-running-alone = Работает на порту { $port } · { $devices ->
        [one] { $devices } устройство
       *[other] устройств: { $devices }
    }, подключено: { $connected } · Herdr не запущен
settings-remote-health-not-running = Не работает: { $reason }
settings-remote-service-failed = Не удалось изменить службу: { $error }
settings-remote-revoke-failed = Не удалось отозвать устройство: { $error }
settings-remote-retry = Повторить
# Показывается, пока служба запускает сборку без developer ID и
# брандмауэр macOS включён.
settings-remote-firewall = Телефоны будут заблокированы после изменения этой сборки
settings-remote-firewall-note = Брандмауэр macOS включён, а эта сборка демона не подписана developer ID, поэтому macOS одобряет только именно эту сборку. После пересборки следующий перезапуск Mac или демона заблокирует телефоны, пока кто-то не нажмёт «Разрешить» на этом компьютере. Запускайте удалённое управление из подписанного релиза, чтобы разрешение сохранилось.

settings-remote-section-service = Служба
settings-remote-keep-running-note = Телефоны продолжают работать, а уведомления — приходить. Для сопряжения нового устройства всё равно нужен Sheprd.
settings-remote-presence = Удерживать уведомления на телефоне, пока я здесь
settings-remote-presence-note = Сопряжённые iPhone рядом с этим компьютером по Bluetooth не показывают уведомления, пока вы не отойдёте от него.
settings-remote-restart = Перезапустить демон
settings-remote-restart-note = Запускает его снова из бинарника рядом с Sheprd — как после обновления. Телефоны переподключатся сами.
settings-remote-restart-button = Перезапустить
settings-remote-fleet = Используете несколько компьютеров?
settings-remote-fleet-note = Fleet связывает их все вместе с вашими телефонами, поэтому хост, добавленный на одном, доступен с любого другого.
settings-remote-fleet-open = Открыть Fleet

settings-remote-section-connection = Подключение
settings-remote-bind-all = Все интерфейсы
settings-remote-addresses-none = Сетевой адрес не найден.
settings-remote-while-running = Показывается, пока удалённое управление работает.
settings-remote-certificate-own = Свой CA
settings-remote-certificate-files = Мои файлы
settings-remote-certificate-files-note = Ваш сертификат и ключ, например для собственного домена.
settings-remote-certificate-own-note = Собственный центр сертификации демона, которому на телефоне доверяют один раз. Его отпечаток показывается, пока он работает.
settings-remote-certificate-fingerprint = Собственный центр сертификации демона, которому на телефоне доверяют один раз. CA SHA-256 { $fingerprint }
settings-remote-files = Файлы сертификата
settings-remote-files-certificate = Сертификат
settings-remote-files-key = Приватный ключ
settings-remote-files-invalid = Укажите оба файла абсолютными путями.
settings-remote-files-apply = Использовать эти файлы

settings-remote-section-relays = Relay
settings-remote-relays = Доступ к этому компьютеру из любой сети
settings-remote-relays-none = Нет relay. Телефоны подключаются к этому компьютеру в вашей сети или через Tailscale, когда он работает.
settings-remote-relays-note = Сопряжённые телефоны используют relay, когда прямого пути нет. Relay видит только зашифрованный трафик. Телефон узнаёт о новом relay при следующем прямом подключении.
settings-remote-relay-listening = Слушает
settings-remote-relay-listening-rtt = Слушает · { $ms } мс
settings-remote-relay-standby = Ожидает: подключится, когда его использует сопряжённый телефон
settings-remote-relay-connecting = Подключение…
settings-remote-relay-failed = Ошибка: { $error }
settings-remote-relay-unreported = Демон ещё не сообщил о нём.
# $tags — теги relay из remote.relays, объединённые запятыми.
settings-remote-relay-tags = Теги: { $tags }
settings-remote-relay-remove = Удалить
settings-remote-relay-remove-label = Удалить { $relay }
settings-remote-relay-reconnect = Переподключить
settings-remote-relay-reconnect-label = Переподключить { $relay }
settings-remote-relay-add = Добавить relay
settings-remote-relay-add-note = Адрес relay, который вы запускаете. Добавление или удаление перезапускает демон.
settings-remote-relay-add-button = Добавить
settings-remote-public-relays = Relay Sheprd
settings-remote-public-relays-loading = Загрузка списка…
settings-remote-public-relays-none = Сейчас relay Sheprd недоступны. Запустите свой, чтобы подключаться к этому компьютеру откуда угодно.
settings-remote-public-relays-setup = Как запустить свой
settings-remote-public-relays-validated = Подтверждено { $signer }. Добавьте, чтобы слушать на нём.
settings-remote-public-relay-named = { $name } ({ $region })
settings-remote-public-relay-added = Добавлен
settings-remote-public-relay-add-label = Добавить { $relay }
settings-remote-relay-invalid = Это не адрес relay. Укажите адрес, например { $example }.

settings-remote-section-notifications = Уведомления
settings-remote-notifications-note = «Общее» говорит, какой чат требует внимания, без текста; «Фрагмент» добавляет короткий отрывок сообщения.
settings-remote-privacy-generic = Общее
settings-remote-privacy-excerpt = Фрагмент
settings-remote-live-activities = Живые действия
settings-remote-live-activities-note = «Подробно» показывает чат и его текущий шаг на экране блокировки сопряжённого iPhone; вопросы и кнопки ответа также требуют режима «Фрагмент». «Общее» показывает только агента и то, что он делает в целом. Телефон может запросить меньше в своих настройках.
settings-remote-live-activities-detailed = Подробно
settings-remote-live-activities-generic = Общее

settings-remote-section-devices = Устройства
settings-remote-idle-note = Устройство, которое не подключалось столько времени, забывается и должно пройти сопряжение заново.
settings-remote-idle-day = 1 день
settings-remote-idle-week = 1 неделя
settings-remote-idle-month = 1 месяц
settings-remote-idle-never = Никогда
settings-remote-devices-none = Пока ни одно устройство не сопряжено.
settings-remote-devices-count = { $count ->
        [one] { $count } устройство может управлять вашими чатами.
        [few] { $count } устройства могут управлять вашими чатами.
       *[other] { $count } устройств могут управлять вашими чатами.
    }
settings-remote-device-revoke-ask = Отозвать его? Его сессии сразу завершатся, а уведомления перестанут приходить — здесь и на машинах, с которыми оно было сопряжено отсюда.
settings-remote-device-cancel = Отмена
settings-remote-device-revoke = Отозвать
settings-remote-device-revoke-open = Отозвать…
settings-remote-device-revoke-confirm = Подтвердить отзыв

settings-remote-pair-off = Включите удалённое управление, затем отсканируйте код камерой телефона.
settings-remote-pair-ready = Отсканируйте код камерой телефона, затем подтвердите телефон здесь.
settings-remote-pair-connected = { $count ->
        [one] Подключён { $count } телефон.
        [few] Подключено { $count } телефона.
       *[other] Подключено { $count } телефонов.
    } Отсканируйте код камерой другого телефона, чтобы добавить его.
settings-remote-pair-button = Сопрячь устройство…
settings-remote-pair-no-window = Откройте окно Sheprd, чтобы сопрячь устройство.

settings-remote-history-reload-failed = Сохранено; перезагрузка демона хоста не поставлена в очередь: { $error }

## Токен прослушивания приватного relay.

settings-remote-relay-token-button = Токен
# $relay — имя или адрес relay.
settings-remote-relay-token-label = Задать токен прослушивания для { $relay }
# $relay — адрес relay.
settings-remote-relay-token = Токен прослушивания для { $relay }
settings-remote-relay-token-note = Этот relay приватный: он принимает только компьютеры с его токеном прослушивания. Вставьте токен, который дал вам оператор. Он остаётся на этом компьютере и на компьютерах, с которыми Sheprd делится relay, но никогда не попадает в конфиг.
settings-remote-relay-token-placeholder = Токен прослушивания
settings-remote-relay-token-invalid = Токен прослушивания должен содержать от 16 до 255 символов без пробелов.
settings-remote-relay-token-save = Сохранить
settings-remote-relay-token-forget = Забыть
settings-remote-relay-token-cancel = Отмена
settings-remote-relay-linked = Добавить приватный relay по ссылке?
# $relay — адрес relay из ссылки.
settings-remote-relay-linked-note = { $relay }. Его токен прослушивания пришёл вместе со ссылкой; Sheprd хранит его на этом компьютере. Добавляйте его только если вы развернули этот relay или доверяете тому, кто прислал ссылку.
settings-remote-relay-linked-dismiss = Закрыть

settings-remote-lan-blocked = Брандмауэр может блокировать локальные подключения к TCP-порту { $port }
settings-remote-lan-note = Разрешить устройствам в сети { $subnet } подключаться напрямую до перезагрузки брандмауэра NixOS. Требуются права администратора.
settings-remote-lan-allow = Разрешить доступ по LAN
settings-remote-lan-dismiss = Скрыть
settings-remote-nixos-failed = Не удалось изменить правило, добавленное Sheprd в брандмауэр NixOS: { $error }. Возможно, оно всё ещё пропускает устройства локальной сети. Повторите попытку или перезагрузите брандмауэр, чтобы удалить его.
settings-remote-lan-ufw-note = Включён ufw, и он отклоняет соединения, не разрешённые правилами. Если другие устройства в этой сети не могут подключиться напрямую, выполните: { $command }. Предупреждение исчезнет, когда одно из них подключится.
settings-remote-lan-rules-note = Правила { $firewall } на этом компьютере отбрасывают входящие соединения, и ни одно не называет этот порт. Если другие устройства в этой сети не могут подключиться напрямую, разрешите TCP-порт { $port } для { $subnet }. Предупреждение исчезнет, когда одно из них подключится.
settings-remote-lan-macos-all-note = macOS блокирует все входящие соединения. Отключите это в разделе «Системные настройки» > «Сеть» > «Брандмауэр» > «Параметры».
settings-remote-lan-macos-app-note = macOS блокирует входящие соединения для sheprd-remote-control. Разрешите их в разделе «Системные настройки» > «Сеть» > «Брандмауэр» > «Параметры».
settings-remote-lan-windows-note = Ни одно правило брандмауэра Windows не пропускает устройства к sheprd-remote-control. Разрешите его в разделе «Безопасность Windows» > «Брандмауэр и защита сети» > «Разрешить работу с приложением через брандмауэр».
settings-remote-firewalld = Правило межсетевого экрана нужно изменить
settings-remote-firewalld-declined = Вы решили не одобрять изменение межсетевого экрана. Повторите, чтобы вас спросили снова.
settings-remote-firewalld-applying = Изменение правила межсетевого экрана для удалённого управления…
settings-remote-firewalld-note = На этом компьютере работает firewalld, но правило для порта удалённого управления изменить не удалось: { $error }. Повторите, чтобы одобрить изменение, или измените правило для порта { $port } сами с помощью firewall-cmd.
settings-remote-relay-share = Поделиться с вашими компьютерами
settings-remote-relay-share-button = Поделиться сейчас
settings-remote-relay-share-none = Компьютеры вашего парка и машины, к которым вы подключаетесь, получат эти реле и их токены прослушивания, чтобы оставаться доступными через них. Пока не с кем поделиться.
settings-remote-relay-share-running = Поделились с { $running } из { $machines } { $machines ->
    [one] компьютера
   *[other] компьютеров
}
settings-remote-relay-share-took = { $took } из { $machines } { $machines ->
    [one] компьютера слушает
   *[other] компьютеров слушают
}
settings-remote-relay-departed = Сменить токены ваших приватных реле
settings-remote-relay-departed-dismiss = Скрыть
settings-remote-relay-departed-note = { $computers } покинули ваш парк, но { $count ->
    [one] всё ещё хранит
   *[other] всё ещё хранят
}
