# Диалог «Поделиться этой сессией» (фаза 2: общий доступ к сессии только для чтения).

remote-share-title = Поделиться этой сессией
remote-share-subtitle = Только чтение · Агент остаётся на этой машине
remote-share-subtitle-host = Только чтение · Размещено на { $host }
remote-share-subtitle-relayed = Только чтение · Через relay этой машины ({ $host })
remote-share-subtitle-probing = Проверка { $host }…
remote-share-probing = Проверка удалённого управления на { $host }…
remote-share-host-unsupported = { $host } не может размещать этот общий доступ, а эта машина не может ретранслировать сессии с хоста этого типа.
remote-share-off = Удалённое управление выключено
remote-share-off-detail = Включите удалённое управление в Настройках, чтобы создавать временные ссылки только для чтения через relay.
remote-share-unavailable = Общий доступ к сессии недоступен в этом окне.
remote-share-open-settings = Открыть настройки удалённого управления

remote-share-permissions-label = Доступ
remote-share-view-only = Только просмотр
remote-share-view-only-detail = Гости могут читать разрешённые сообщения. Без запросов, подтверждений, файлов и терминалов.

remote-share-mode-label = Режим доступа
remote-share-mode-live = Вживую
remote-share-mode-static = Снимок
remote-share-mode-live-note = Транслируется вживую, пока этот компьютер остаётся онлайн.
remote-share-mode-static-note = Загружает зашифрованную копию на relay. Остаётся доступной до истечения срока, даже когда этот компьютер выключен.
remote-share-mode-static-probing = Проверка, как долго этот relay хранит снимки…
remote-share-mode-static-unsupported = Этот relay не хранит статические снимки. Выберите другой relay или поделитесь вживую.

remote-share-history-label = История разговора
remote-share-history-from-now = С этого момента
remote-share-history-all = Весь разговор

remote-share-tools-label = Вывод инструментов
remote-share-tools-off = Исключён
remote-share-tools-on = Включить текст инструментов
remote-share-tools-note = Пути к файлам, diff, изображения и дескрипторы терминала всегда исключены.

remote-share-card-label = Предпросмотр ссылки
remote-share-card-none = Без изображения
remote-share-card-activity = Активность
remote-share-card-transcript = Транскрипт
remote-share-card-loading = Подготовка предпросмотра ссылки…
remote-share-card-unsupported = Этот хост пока не может создавать предпросмотры ссылок.
remote-share-card-note = Показывается там, где размещена ссылка. Любой, у кого есть ссылка, может увидеть это изображение, а сайты вроде X сохраняют его копию.
remote-share-card-from-now = Доступ открыт с этого момента, поэтому на изображении нет более ранних сообщений.
remote-share-card-created = Предпросмотр ссылки: { $card }
remote-share-card-relay-unsupported = Этот relay не поддерживает предпросмотр ссылок, поэтому ссылка будет без изображения.

remote-share-expiry-label = Ссылка истекает через
remote-share-expiry-15m = 15 мин
remote-share-expiry-1h = 1 час
remote-share-expiry-6h = 6 часов
remote-share-expiry-12h = 12 часов
remote-share-expiry-custom = Свой срок
remote-share-expiry-minutes = { $minutes } мин
remote-share-expiry-hours = { $hours ->
    [one] { $hours } час
   *[other] { $hours } ч
}
remote-share-expiry-hours-minutes = { $hours } ч { $minutes } мин
remote-share-expiry-days = { $days ->
    [one] { $days } день
   *[other] { $days } дн.
}
remote-share-expiry-hint = Вы можете прекратить общий доступ раньше в любой момент.
remote-share-expiry-static-hint = Этот relay хранит снимки до { $max }. Пока есть связь, вы можете удалить его раньше.

remote-share-relay-label = Релей
remote-share-relay-none = Relay не слушает. Настройте relay в «Настройки > Удалённое управление», чтобы создать ссылку.

remote-share-preview-label = Предпросмотр для гостя
remote-share-preview-loading = Загрузка предпросмотра для гостя…
remote-share-preview-empty-from-now = Предыдущие сообщения не будут доступны. Гости увидят только сообщения, отправленные после создания ссылки.
remote-share-preview-empty = Пока нет сообщений, которыми можно поделиться.
remote-share-preview-count = { $count ->
    [one] Гостям видно { $count } сообщение
    [few] Гостям видно { $count } сообщения
   *[other] Гостям видно { $count } сообщений
}
remote-share-preview-warning = Выбранный текст передаётся как есть и не редактируется автоматически.
remote-share-preview-role-user = Вы
remote-share-preview-role-agent = Агент
remote-share-preview-role-tool = Инструмент

remote-share-create = Создать ссылку-приглашение
remote-share-creating = Создание ссылки…
remote-share-create-static = Создать ссылку на снимок
remote-share-creating-static = Загрузка снимка…
remote-share-created-label = Одноразовая ссылка-приглашение
remote-share-created-static-label = Статическая ссылка на снимок
remote-share-created-note = Любой, у кого есть эта ссылка, сможет просматривать эту сессию до истечения срока.
remote-share-created-static-note = Любой, у кого есть эта ссылка, сможет просматривать этот снимок до истечения срока, даже когда этот компьютер выключен.
remote-share-copy = Скопировать ссылку
remote-share-copied = Скопировано

remote-share-active-title = Активные доступы для этого чата
remote-share-active-row = { $history } · { $tools } · { $relay }
remote-share-active-row-card = { $history } · { $tools } · { $card } · { $relay }
remote-share-active-snapshot = Снимок
remote-share-stop = Прекратить доступ
remote-share-delete = Удалить
remote-share-stopping = Остановка…
remote-share-close = Закрыть
remote-share-retry = Повторить
