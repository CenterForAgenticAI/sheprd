# Настройки > Хранилище секретов: настольное хранилище секретов (docs/mobile-secret-vault-plan.md, Desktop vault).
settings-vault-section = Хранилище секретов
settings-vault-lead = Секреты, которые могут использовать ваши агенты, запечатанные на этом компьютере. Для просмотра списка разблокировка не нужна; для чтения значения — нужна.
settings-vault-status = Блокировка хранилища
settings-vault-status-description = Разблокируйте только на этот раз или на десять минут, заблокируйте сейчас и примите ожидающие учётные данные Sheprd.
settings-vault-locked = Заблокировано
settings-vault-locked-description = Значения остаются запечатанными. Разблокируйте, чтобы показать, изменить или заполнить секреты.
settings-vault-unlocked = Разблокировано
settings-vault-unlocked-description = Разблокировано на { $time }. Оно блокируется при блокировке экрана, засыпании компьютера или выходе из Sheprd.
settings-vault-unlock-once = Только на этот раз
settings-vault-unlock-window = Разрешить на 10 минут
settings-vault-lock-now = Заблокировать сейчас · { $time }
settings-vault-unlocking = Разблокировка…
settings-vault-working = Выполнение…
settings-vault-unavailable = Хранилище секретов недоступно
settings-vault-unavailable-description = Sheprd не смог найти свой каталог конфигурации, где находится хранилище секретов.
settings-vault-reading = Чтение хранилища секретов…
settings-vault-failed = Действие с хранилищем секретов не выполнено
settings-vault-pending = { $count ->
    [one] Ожидают { $count } учётные данные Sheprd
    [few] Ожидают { $count } учётных данных Sheprd
    [many] Ожидают { $count } учётных данных Sheprd
   *[other] Ожидают { $count } учётных данных Sheprd
}
settings-vault-pending-description = Сохранено, пока хранилище секретов было заблокировано: { $names }.
settings-vault-absorb = Принять ожидающие: { $count }
settings-vault-absorbed = Принято ожидающих учётных данных: { $count }. { $conflicts ->
    [0] {""}
   *[other] { $conflicts } остаются в ожидании: у вашей записи то же имя.
}
settings-vault-entries = Секреты
settings-vault-entries-search = Имена, метки, области и синхронизация секретов в хранилище.
settings-vault-entries-description = { $count ->
    [0] Секретов пока нет. Добавьте один, чтобы заполнять запросы секретов агентов из хранилища.
    [one] { $count } секрет.
    [few] { $count } секрета.
    [many] { $count } секретов.
   *[other] { $count } секретов.
}
settings-vault-add = Добавить секрет
settings-vault-reveal = Показать
settings-vault-hide = Скрыть · { $seconds }с
settings-vault-edit = Изменить
settings-vault-delete = Удалить
settings-vault-delete-confirm = Удалить { $name }
settings-vault-cancel = Отмена
settings-vault-sync-synced = Синхронизировано
settings-vault-sync-leased = Арендовано у { $owner }
settings-vault-sync-local = Только локально
settings-vault-origin-sheprd = Sheprd
settings-vault-origin-user = Вы
settings-vault-deliveries = { $count ->
    [one] { $count } доставка
    [few] { $count } доставки
    [many] { $count } доставок
   *[other] { $count } доставок
}
settings-vault-scope-anywhere = Спрашивать каждый раз
settings-vault-scope-any = Любой компьютер
settings-vault-scope-this = Этот компьютер
settings-vault-scope-computers = { $count ->
    [one] { $count } компьютер
    [few] { $count } компьютера
    [many] { $count } компьютеров
   *[other] { $count } компьютеров
}
settings-vault-scope-repositories = { $count ->
    [one] { $count } репозиторий
    [few] { $count } репозитория
    [many] { $count } репозиториев
   *[other] { $count } репозиториев
}
settings-vault-form-add = Новый секрет
settings-vault-form-edit = Изменить { $name }
settings-vault-form-name = Имя
settings-vault-form-label = Метка
settings-vault-form-label-placeholder = Для чего это
settings-vault-form-note = Заметка
settings-vault-form-value = Значение
settings-vault-form-value-placeholder = Вставьте секрет
settings-vault-form-value-keep = Оставьте пустым, чтобы сохранить текущее значение
settings-vault-form-scope = Кто может его получить
settings-vault-form-repositories = Репозитории
settings-vault-form-repositories-placeholder = github.com/owner/repo, через запятую
settings-vault-form-destination = Назначение по умолчанию
settings-vault-form-save = Сохранить
settings-vault-form-saving = Сохранение…
settings-vault-form-invalid-name = Используйте буквы, цифры и подчёркивания, начиная с буквы или подчёркивания.
settings-vault-form-duplicate-name = Другой секрет уже называется { $name }.
settings-vault-form-invalid-text = Метка или заметка слишком длинная.
settings-vault-form-missing-value = Введите значение.
settings-vault-form-invalid-destination = Используйте env-file:PATH, file:PATH, keychain:NAME или env.
settings-vault-form-not-read = Дождитесь, пока хранилище секретов будет прочитано.
settings-vault-sync = Синхронизация между устройствами
settings-vault-sync-search = Как записи хранилища секретов попадают на другие ваши устройства.
settings-vault-sync-member = Этот компьютер входит в fleet: записи синхронизируются с участниками, которых покрывает их область, а изменения отсюда доходят до ваших телефонов как предложения.
settings-vault-sync-none = Этот компьютер не входит ни в один fleet, поэтому записи остаются здесь.
settings-vault-methods = Способы разблокировки
settings-vault-methods-description = Каждый способ оборачивает один и тот же ключ хранилища, и любой из них разблокирует его.
settings-vault-methods-none = Пока ничего не подключено. Первая разблокировка подключит связку ключей этого компьютера.
settings-vault-method-keyring = Связка ключей этого компьютера
settings-vault-method-touch-id = Touch ID
settings-vault-method-hello = Windows Hello
settings-vault-method-fido2 = Ключ безопасности
settings-vault-method-gpg = Карта GPG
settings-vault-method-phone = Сопряжённый телефон
settings-vault-method-remove = Удалить
settings-vault-sync-now = Синхронизировать сейчас
settings-vault-syncing = Синхронизация…
settings-vault-sync-peers = { $count ->
    [0] Пока ни одно устройство не получает хранилище секретов
    [one] { $count } устройство получает хранилище секретов
    [few] { $count } устройства получают хранилище секретов
    [many] { $count } устройств получают хранилище секретов
   *[other] { $count } устройств получают хранилище секретов
}
settings-vault-sync-never = никогда не синхронизировалось
settings-vault-sync-last-ok = последняя синхронизация { $ago }
settings-vault-sync-last-failed = последняя синхронизация не удалась { $ago }
settings-vault-sync-resync = Требуется повторная синхронизация
settings-vault-sync-pending = ожидает: { $count }
settings-vault-sync-conflicts = Не применено, запись с таким именем здесь уже есть: { $names }.
settings-vault-ago-now = только что
settings-vault-ago-minutes = { $count } мин назад
settings-vault-ago-hours = { $count } ч назад
settings-vault-ago-days = { $count } дн назад
settings-vault-enroll = Подключить
settings-vault-enroll-phone = Сопряжённый телефон { $phone }
settings-vault-enroll-phone-description = Разблокируйте с этого телефона через Face ID или отпечаток пальца, когда другого способа под рукой нет.
settings-vault-hardware = Аппаратный ключ
settings-vault-hardware-unchecked = Искать ключ GPG на смарт-карте или ключе безопасности. Ключи только в программной реализации отклоняются.
settings-vault-hardware-card = Карта GPG { $serial } содержит ключ { $key }.
settings-vault-hardware-check = Проверить карту GPG
settings-vault-hardware-checking = Проверка…
