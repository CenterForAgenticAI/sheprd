# Страница «Обзор»: агенты на всех хостах, отсортированные по тому, что требует внимания пользователя.
# Имена агентов, рабочих пространств, веток и хостов показываются как есть.

overview-title = Обзор
overview-pinned = Закреплённые
overview-needs-you = Ждут вас
overview-ready-for-review = Готово к проверке
overview-working = Работает
overview-idle = Бездействует
# Сворачиваемые разделы под списком, каждый со своим количеством.
overview-snoozed = Отложенные
overview-settled = Убранные
overview-closed = Закрытые
overview-alerts = Недавние уведомления
# Строка, в которую сворачиваются агенты, бездействующие больше часа.
overview-long-idle = +{ $count } бездействуют
# Третья строка, когда интеграция агента не сообщает, что он делает:
# его имя, затем состояние, например «pi · заблокирован».
overview-row-doing = { $agent } · { $state }
# Где работает агент строки, если это собственная папка репозитория,
# а не связанное рабочее дерево.
overview-main-checkout = основная рабочая копия
# Переключатель рядом со сводкой между списком и доской.
overview-mode-list = Список
overview-mode-board = Доска
# Под колонками доски; нажатие показывает список, где они есть.
overview-board-idle = { $count ->
        [one] { $count } бездействующий агент · показать в списке
        [few] { $count } бездействующих агента · показать в списке
       *[other] { $count } бездействующих агентов · показать в списке
    }
# Компактные фильтры панели команд, поиск, группировка и быстрый ответ.
overview-filter-all = Все
overview-search-placeholder = Фильтр по задаче, репозиторию, ветке…
overview-group-status = Статус
overview-group-repo = Репозиторий
overview-group-host = Хост
overview-inline-reply-send = Отправить
overview-no-matches = Нет агентов, подходящих под этот фильтр
# Вторая строка отложенной записи; $time — когда она проснётся, например 18:00 или Mon 09:00.
overview-wakes = Проснётся { $time }
# Метка у строки, отсрочка которой закончилась.
overview-woke = Проснулся
# Неудачный запуск оркестратора; $title — его задача или pull request.
overview-run-failed = Запуск не удался: { $title }

# Коммиты, на которые ветка впереди или позади своего upstream.
overview-inspector-drift = ↑{ $ahead } ↓{ $behind }

# Действия со строкой.
overview-reopen = Открыть снова
overview-forget = Забыть
overview-snooze = Отложить
overview-settle = Убрать
overview-pin = Закрепить
overview-unpin = Открепить
overview-unsettle = Вернуть
overview-wake-now = Разбудить сейчас
overview-open = Открыть
overview-reply = Ответить
overview-snooze-until = Отложить до
overview-preset-hour = Через 1 час
overview-preset-hours = Через 3 часа
overview-preset-evening = Сегодня вечером
overview-preset-tomorrow = Завтра
overview-preset-next-week = На следующей неделе
# Время в другой день, не сегодня: $day — день недели, $time — время.
overview-weekday-time = { $day ->
        [mon] Пн
        [tue] Вт
        [wed] Ср
        [thu] Чт
        [fri] Пт
        [sat] Сб
       *[sun] Вс
    } { $time }
# Как долго строка находится в своём состоянии, в крупнейшей единице.
overview-elapsed-now = сейчас
overview-elapsed-minutes = { $minutes }м
overview-elapsed-hours = { $hours }ч
overview-elapsed-days = { $days }д

overview-empty-title = Нет агентов для просмотра
overview-empty = «Обзор» собирает агентов со всех хостов, к которым подключено это окно: сначала тех, кто ждёт вас, и неудавшиеся запуски, затем завершённую работу, готовую к проверке, работающих агентов и бездействующих. Ответьте строке, не открывая её, или отложите/уберите её; закрытый агент ждёт в разделе «Закрытые», чтобы его можно было открыть снова.

# Колонка хоста.
overview-hosts = Хосты
overview-connecting = Подключение…
overview-not-connected = Не подключено
overview-agents = { $total ->
        [0] Нет агентов
        [one] { $total } агент
        [few] { $total } агента
       *[other] { $total } агентов
    }
overview-agents-working = { $total ->
        [one] { $total } агент
        [few] { $total } агента
       *[other] { $total } агентов
    } · работает { $working }
# Индикаторы на карточке хоста, сокращённо.
overview-meter-cpu = CPU
overview-meter-memory = ПАМ
overview-meter-gpu = GPU
overview-meter-vram = VRAM
overview-meter-disk = Диск

# Повторное открытие закрытого агента.
overview-session-gone = Исходная сессия агента больше не подключена
overview-tab-opening = Другая вкладка всё ещё открывается
overview-host-switch = Не удалось переключиться на хост агента
overview-host-timeout = Хост агента не ответил вовремя
overview-workspace-closed = Рабочее пространство агента закрыто
overview-reopen-failed = Агент не открылся снова: { $error }

# Выбор строк через Shift или Cmd/Ctrl и панель действий над ними.
overview-selected = Выбрано: { $count }
overview-selection-clear = Снять выделение

# Ответ агентам без их открытия.
overview-reply-title = { $count ->
        [one] Ответить { $name }
        [few] Ответить агентам: { $count }
       *[other] Ответить агентам: { $count }
    }
overview-reply-note = Отправляется, когда агент снова окажется в приглашении, но никогда поверх запроса подтверждения. До этого ответы ждут в этом окне.
overview-reply-field = Ответ
overview-reply-send = Поставить ответ в очередь
overview-reply-cancel-dialog = Отмена
overview-reply-too-long = Этот ответ слишком длинный для отправки. Сократите его или откройте агента и вставьте там.
# Состояние ответа в очереди, показывается перед его текстом под строкой.
overview-reply-waiting = Ожидание приглашения
overview-reply-sending = Отправка
overview-reply-failed = Не отправлено: { $error }
overview-reply-cancel = Отменить
overview-reply-dropped = Агент исчез, поэтому этот ответ не был отправлен: { $text }
overview-reply-unsupported = Для ответов нужна команда herdr на хосте агента, которую этот клиент не может запустить
overview-reply-skipped = { $count ->
        [one] { $count } выбранная строка не может принять ответ
        [few] { $count } выбранные строки не могут принять ответ
       *[other] { $count } выбранных строк не могут принять ответ
    }
overview-reply-not-queued = { $count ->
        [one] { $count } ответ не был поставлен в очередь
        [few] { $count } ответа не были поставлены в очередь
       *[other] { $count } ответов не были поставлены в очередь
    }

# Уведомление в разделе «Недавние уведомления», чья панель исчезла.
overview-alert-gone = Этой панели больше нет
# Команда Notification History, когда ни один хост ещё не сохранил уведомление.
overview-alerts-empty = Уведомлений пока нет
# Кнопка раздела «Недавние уведомления»: запускает Clear All Notifications,
# что также закрывает всплывающие уведомления и системные уведомления приложения во всех окнах.
overview-alerts-clear = Очистить
# Подсказка этой кнопки.
overview-alerts-clear-hint = Очистить все уведомления во всех окнах: уведомления, всплывающие окна и системные уведомления приложения
# Та же команда в верхней части страницы, в заголовке рядом со счётчиками,
# показывается, пока есть уведомление или всплывающее окно для очистки. Использует ту же подсказку.
overview-clear-all = Очистить всё
# Хост, который строка агента Herdr 2 показывает, когда на этом компьютере не запущен Herdr 1.
overview-core-host = Этот компьютер

overview-inline-when-free = Отправить, когда освободится…
overview-inline-queue = В очередь
overview-answer-sending = Отправка: { $answer }
overview-answer-undo = Отменить
overview-answer-sent = Отправлено: { $answer }
overview-answer-in-chat = Откройте чат, чтобы ответить
overview-run-dismiss = Скрыть
overview-runs-more = { $count ->
        [one] +{ $count } ещё упавший запуск
        [few] +{ $count } ещё упавших запуска
        [many] +{ $count } ещё упавших запусков
       *[other] +{ $count } ещё упавших запусков
    }
overview-hosts-offline = +{ $count } не в сети
overview-hosts-offline-hide = Скрыть неактивные
