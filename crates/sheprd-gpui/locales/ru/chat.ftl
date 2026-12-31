# Чаты агентов: макеты, в которых они рисуются, место запуска нового чата
# и всё, что показывает панель чата.

chat-layout-timeline = Хронология
chat-layout-bubbles = Пузыри
chat-layout-terminal = Терминал
chat-layout-document = Документ
chat-layout-cards = Карточки
chat-layout-imessage = iMessage
chat-layout-ia = iA
chat-layout-opencode = OpenCode
chat-status-commands = команды
chat-launcher-agent = Кнопка агента
chat-launcher-plus = При наведении на +
chat-launcher-beside = После +
chat-launcher-leading = Перед вкладками
chat-launcher-trailing = Справа
chat-launcher-button = Одна кнопка
chat-launcher-off = Выключено

# Как выглядит HTML-блок агента в начале (Настройки > Чат).
# Вид представлений, которые агенты показывают в чате.
chat-component-look-auto = Авто
chat-component-look-quiet = Сдержанный
chat-component-look-card = Карточка
chat-component-look-tiles = Плитки
chat-component-look-instrument = Инструмент
chat-html-render-always = Всегда
chat-html-render-never = Никогда
chat-html-render-default = По нажатию

# Заголовок панели чата: состояние агента, клиенты, которые на него смотрят,
# и кнопка возврата в чат из собственного терминала агента.
chat-status-starting = Запуск
chat-status-idle = Ожидает
chat-status-working = Работает
chat-status-failed = Ошибка
chat-status-exited = Завершён
# $status — одно из состояний выше; $elapsed — сколько длился ход,
# например "12s".
chat-status-elapsed = { $status } { $elapsed }
chat-needs-input = Нужен ввод
chat-reconnecting = Переподключение…
# Показывается в заголовке, пока сохранённая или кэшированная расшифровка
# догоняет живой поток.
chat-syncing = Синхронизация…
chat-header-actions = Управление чатом
chat-share = Поделиться
chat-sharing = Общий доступ
chat-sharing-watching = Общий доступ · смотрят: { $count }
chat-vm-live = Вживую
# $kb — размер последнего сжатого кадра в килобайтах.
chat-vm-live-size = Вживую · { $kb } KB
chat-vm-idle = Вживую · простой
chat-vm-slow = Эко
chat-vm-slow-size = Эко · { $kb } KB
chat-vm-paused = Приостановлено
chat-vm-starting = Запуск…
chat-vm-stopped = Остановлено
chat-vm-mode-live = Вживую
chat-vm-mode-slow = Эко
chat-vm-pause = Пауза
chat-vm-resume = Продолжить
chat-vm-expand = Развернуть
chat-vm-compact = Свернуть
# $kb — размер последнего сжатого кадра в килобайтах.
chat-vm-frame-size = { $kb } KB
chat-vm-open-tab = Открыть вкладку
# $name — имя виртуальной машины.
chat-vm-connecting = Подключение к { $name }…
chat-display-offline = { $name } не в сети
chat-display-unauthorized = Нажмите «Разрешить отладку по USB» на { $name }
chat-display-update-acp = Обновите sheprd-acp на этом хосте, чтобы транслировать экраны
chat-show-chat = Чат
chat-jump-to-end = Перейти к последнему сообщению
chat-jump-waiting = Новый вывод ниже
chat-pinned-prompt = Перейти к этому запросу
chat-first-prompt = Первый запрос
chat-first-prompt-automated = Автоматически
chat-first-prompt-go = Перейти к первому запросу
chat-first-prompt-copied = Первый запрос скопирован

# Центр подключённого чата до первого сообщения.
chat-empty-starting-title = Запуск агента
chat-empty-starting-hint = Агент готовится. Его ответы появятся здесь.
chat-empty-working-title = Агент работает
chat-empty-working-hint = Его первый ответ появится здесь.
chat-empty-ended-title = Разговора ещё нет
chat-empty-ended-hint = Агент остановился до начала разговора.
chat-empty-title = Начните разговор
chat-empty-prompt-hint = Задайте вопрос или опишите задачу в поле ввода ниже.
chat-empty-terminal-hint = Введите текст в терминале агента, чтобы начать разговор.
chat-empty-read-only-hint = Этот чат не принимает запросы; его разговор появится здесь.

# Поле ввода.
chat-composer-placeholder = Сообщение агенту: / для команд, Shift-Enter для новой строки
chat-composer-closed = Агент не принимает запросы
chat-composer-restart = { $agent } завершился: отправьте запрос, чтобы запустить его снова
chat-read-only-hint = Продолжите этот разговор в его терминале.
chat-reply-in-terminal = Ответить в терминале
# Предложенные агентом следующие сообщения в виде чипов над полем ввода.
chat-run-unsupported = Этот чат не умеет выполнять команды; начните новый чат
chat-next-label = Далее
chat-next-hint = Удерживайте или Alt-клик, чтобы добавить в черновик
chat-next-all = Добавить всё
chat-next-add = Добавить в черновик
# Предлагается, когда чат перехватил другой агент, а разговор передаётся ему
# только вместе с запросом, или когда человек остановил ход: отправляется
# как этот запрос.
chat-next-continue = Продолжите с того места, где остановились
# Файлы, копируемые на SSH-хост перед отправкой запроса. $host — его имя.
chat-copying-files = { $count ->
    [one] Копирование { $count } файла на { $host }…
    [few] Копирование { $count } файлов на { $host }…
   *[other] Копирование { $count } файлов на { $host }…
}
chat-preparing-pictures = { $count ->
    [one] Подготовка { $count } картинки…
    [few] Подготовка { $count } картинок…
   *[other] Подготовка { $count } картинок…
}
# Кнопка выбора файлов.
chat-files-attach = Прикрепить
# $error объясняет причину словами системы или приложения.
chat-files-not-attached = Файлы не прикреплены: { $error }
chat-image-not-attached = Изображение не прикреплено: { $error }
chat-text-not-attached = Вставленный текст не прикреплён: { $error }
chat-files-too-many = Запрос принимает не больше файлов: { $count }
chat-files-copying = Файлы ещё копируются; отправьте, когда они прикрепятся
chat-prompt-too-long = Запрос длиннее, чем принимает агент
chat-select-less = Выделите меньше текста для копирования
# $error — почему чат не запустился.
chat-start-failed = Чат не запустился: { $error }
# $error — почему агент терминала не перешёл в чат.
chat-convert-failed = Агент не перешёл в чат: { $error }

# Ввод в терминал агента под чатом, показанным в его терминале.
chat-input-awaiting-fit = Активируйте, чтобы подогнать ввод агента
chat-input-blocked = Ожидается вопрос или подтверждение · исходный ввод агента
chat-input-ready = Ввод агента · та же сессия
chat-input-fit = Подогнать ввод
chat-input-compact = Свернуть ввод
chat-input-expand = Развернуть ввод

# Кто что сказал и что делает агент.
chat-you = Вы
chat-delivered = Доставлено
chat-typing = печатает…
chat-queued = В очереди
chat-steering = Направление
chat-held = Удержано
chat-send-now = Отправить сейчас
chat-steer-hint = Направить текущий ход этим сообщением
chat-working = Работает
chat-working-writing = Пишет
chat-working-thinking = Думает
chat-working-waiting = Ждёт фоновой работы
# Что агент делает сейчас: одно из слов выше или выполняемый шаг.
chat-working-doing = { $doing }…
# Над чем работает выполняемый шаг, когда он называет файл.
chat-working-deleting = Удаляет { $target }
chat-working-editing = Изменяет { $target }
chat-working-moving = Перемещает { $target }
chat-working-reading = Читает { $target }
chat-working-searching = Ищет { $target }
# Шаги, выполняемые кроме того, что назван в строке работы.
chat-working-more = ещё +{ $count }
# Выполняемые шаги, для которых нет места в открытом списке.
chat-working-hidden = { $count ->
    [one] ещё { $count } шаг не показан
    [few] ещё { $count } шага не показано
   *[other] ещё { $count } шагов не показано
}
# Шаг, который чего-то ждёт, проверяя это снова и снова, например цикл со
# сном между запусками `gh pr checks`, говорит, чего он ждёт.
chat-poll-checks = Ожидание проверок CI для #{ $number }
chat-poll-checks-any = Ожидание проверок CI
# $run — номер запуска CI.
chat-poll-run = Ожидание запуска CI { $run }
chat-poll-run-any = Ожидание запуска CI
chat-poll-pull = Ожидание pull request #{ $number }
# $address — хост и путь сервера, например localhost:8080/health.
chat-poll-address = Ожидание { $address }
chat-poll-path = Ожидание { $path }
# $command — проверка, которую агент повторяет, его же словами.
chat-poll-command = Ожидание { $command }
# Ничего не сказано, чего именно: шаг просто приостановлен.
chat-poll-pause = Ожидание
# Как часто проверяется, в виде "каждые 1m".
chat-poll-every = каждые { $interval }
# Сколько уже ждёт из максимального, которое позволяет команда, в виде "8m 25s из 9m".
chat-poll-progress = { $elapsed } из { $limit }
chat-poll-minutes = { $minutes }m
chat-poll-hours = { $hours }h
chat-answer-cut = Остаток этого ответа слишком длинный, чтобы показать его здесь; «Копировать» берёт его целиком.

# Кнопки копирования и то, что сообщает их вспышка.
chat-copy = Копировать
chat-copy-message-done = Сообщение скопировано
chat-copy-answers-label = Копировать ответы
chat-copy-answers-done = Ответы скопированы
chat-copy-code-label = Копировать код
# Кнопка блока кода, которая переносит его длинные строки или перестаёт это делать.
chat-code-wrap = Переносить
chat-code-unwrap = Не переносить
# Кнопки HTML-блока, переключающие его исходник и страницу.
chat-page-show-code = Показать код
chat-page-render = Отрисовать страницу
chat-copy-code-done = Код скопирован
chat-copy-diff-label = Копировать diff
chat-copy-diff-done = Diff скопирован
chat-copy-original-label = Копировать исходник
chat-copy-original-done = Исходный текст скопирован
chat-copy-latex-label = Копировать LaTeX
chat-copy-latex-done = LaTeX скопирован

# Карточка вызова инструмента: его вид, состояние и вывод.
chat-tool-read = Чтение
chat-tool-edit = Правка
chat-tool-delete = Удаление
chat-tool-move = Перемещение
chat-tool-search = Поиск
chat-tool-run = Запуск
chat-tool-think = Размышление
chat-tool-subagent = Субагент
chat-tool-fetch = Загрузка
chat-tool-mode = Режим
chat-tool-other = Инструмент
chat-tool-state-pending = в ожидании
chat-tool-state-running = выполняется
chat-tool-state-done = готово
chat-tool-state-failed = ошибка
chat-tool-state-stopped = остановлено
# Шаги субагента.
chat-tool-steps = { $count ->
    [one] { $count } шаг
    [few] { $count } шага
   *[other] { $count } шагов
}
# Инструмент, который задаёт вопросы пользователю.
chat-tool-ask-user = Спросить пользователя
chat-tool-more-lines = { $count ->
    [one] ещё { $count } строка
    [few] ещё { $count } строки
   *[other] ещё { $count } строк
}
chat-tool-terminal-elsewhere = Вывод терминала показывается в собственном представлении программы
# $id — идентификатор терминала.
chat-tool-terminal = Терминал { $id }: вывод доступен в терминальном представлении программы.
# Метки на отдельных строках вокруг текста файла до и после изменения.
chat-diff-before = До:
chat-diff-after = После:
chat-diff-written-content = Записанное содержимое (предыдущее недоступно):
# Элементы сверх перечисленных.
chat-more = и ещё { $count }

# Ответы агента на заданные им вопросы в виде Markdown.
chat-answers-preparing = Подготовка ответов…
chat-answers-record = Исходная запись
# $number нумерует вопросы с 1.
chat-question-number = Вопрос { $number }
chat-question-answer = Ответ
chat-question-truncated = … (ответы обрезаны)

# Страницы и картинки в сообщении.
chat-page-show = Показать страницу
chat-page-open-in-browser = Открыть в браузере
chat-page-hide = Скрыть
chat-page-html = HTML-страница
chat-page-html-lines = { $count ->
    [one] HTML-страница · { $count } строка
    [few] HTML-страница · { $count } строки
   *[other] HTML-страница · { $count } строк
}
# HTML-страница, которую агент ещё пишет в своём ответе.
chat-page-html-writing = { $count ->
    [one] Запись HTML-страницы · { $count } строка
    [few] Запись HTML-страницы · { $count } строки
   *[other] Запись HTML-страницы · { $count } строк
}
chat-page-opening = Открытие страницы…
chat-page-opened = Страница открыта в браузере
# $host — имя SSH-хоста.
chat-page-remote = Эта страница находится на { $host }; откройте её там, чтобы увидеть
chat-page-failed = Не удалось показать страницу: { $error }
chat-page-add-result = Добавить результат в сообщение
chat-result-added = Результат добавлен в ваше сообщение; отправьте его, когда будете готовы
chat-result-no-composer = Результат пришёл, но в этом чате нет поля сообщения, куда его вставить
chat-luau-title = Компонент Luau
chat-luau-run = Запустить компонент
chat-luau-starting = Запуск…
chat-luau-paused = Приостановлен, чтобы освободить место другим компонентам
chat-luau-restart = Запустить снова
chat-luau-failed = Компонент остановился: { $error }
chat-picture = Картинка
chat-picture-web = Картинка из интернета
# $host — веб-сервер, с которого приходит картинка.
chat-picture-web-warning = При загрузке { $host } узнает адрес этой машины
chat-picture-load = Загрузить с { $host }
chat-visual-loading = Загрузка изображения…
# Две половины переключателя диаграммы Mermaid или Graphviz: нарисованная
# диаграмма и текст, из которого она нарисована.
chat-diagram-show-diagram = Диаграмма
chat-diagram-show-source = Исходник
chat-visual-image-failed = [изображение] { $error }
# Блок кода без указанного языка.
chat-code = Код
chat-diff = Diff
# $lines и $characters — ограничения, уже отформатированные.
chat-code-truncated = Предпросмотр ограничен { $lines } строками и { $characters } символами на строку; «Копировать код» берёт блок целиком.
chat-math-unavailable = Предпросмотр формулы недоступен; исходный LaTeX показан ниже.
chat-summary = Сводка контекста
chat-summary-show = Показать
chat-summary-hide = Скрыть

# Боковой рейл: план агента, изменённые им файлы и pull request,
# над которыми он работал.
chat-rail-mode-luau = Сессия (Luau)
chat-rail-mode-classic = Классический
chat-rail-plan = План
chat-rail-changed = Изменено
chat-rail-pull-requests = Запросы на слияние
chat-rail-subagents = Субагенты
chat-rail-shells = Оболочки
chat-rail-tasks = Задачи
chat-rail-monitors = Мониторы
chat-rail-running = выполняется: { $count }
chat-rail-ended = завершено: { $count }
chat-rail-status-working = работает
chat-rail-status-running = выполняется
chat-rail-status-watching = наблюдает
chat-rail-status-done = готово
chat-rail-stop = Остановить { $what }
chat-rail-files = { $count ->
    [one] { $count } файл
    [few] { $count } файла
   *[other] { $count } файлов
}
# Выполнено $done из $total шагов плана агента.
chat-plan-progress = План { $done }/{ $total }

# Что ещё выполняется после хода: субагенты, фоновые оболочки и задачи.
chat-running-subagents = { $count ->
    [one] { $count } субагент
    [few] { $count } субагента
   *[other] { $count } субагентов
}
chat-running-shells = { $count ->
    [one] { $count } оболочка
    [few] { $count } оболочки
   *[other] { $count } оболочек
}
chat-running-monitors = { $count ->
    [one] { $count } монитор
    [few] { $count } монитора
   *[other] { $count } мониторов
}
chat-running-tasks = { $count ->
    [one] { $count } задача
    [few] { $count } задачи
   *[other] { $count } задач
}
# $summary перечисляет выполняющееся, например "2 sub-agents · 1 task".
chat-running-still = { $summary } всё ещё выполняется
chat-running-what = Что
chat-running-time = Время
chat-running-status = Статус
chat-running-running = Выполняется
chat-running-done = Готово
chat-running-failed = Ошибка
chat-running-stopped = Остановлено

# Меню настроек агента в заголовке чата.
chat-settings-search = Поиск…
chat-settings-hint = { $name }: { $value }
chat-settings-mode = Режим
chat-settings-agent = Агент
chat-settings-auto-accept = Автопринятие
chat-settings-auto-accept-on = Принимает автоматически
chat-settings-auto-accept-off = Спрашивает сначала
chat-settings-no-match = Нет совпадений

# Карточки и формы, которые показывает ответ агента. $title — собственная
# подпись действия, $caption — что произойдёт при нажатии.
chat-form-action = { $title } · { $caption }
chat-form-draft = Добавить в сообщение
chat-form-send = Отправить агенту
chat-form-read-only = Расшифровка только для чтения
# Диапазон, который принимает ползунок.
chat-form-range = от { $min } до { $max }
chat-form-not-ready = Агент не готов принять эту форму
chat-form-busy = Завершите текущее сообщение, прежде чем отправить эту форму

chat-file-open = Открыть
# Выбирает вложение в Finder (macOS) или его папку в других системах.
chat-file-reveal = Показать в Finder
chat-file-reveal-folder = Показать в папке
chat-file-download = Скачать
chat-file-copy = Копировать
chat-file-copied = Файл скопирован
chat-file-on-host = Файл на компьютере агента

chat-gif-play = Воспроизвести GIF
chat-gif-pause = Приостановить GIF
chat-viewer-previous = Предыдущее
chat-viewer-next = Следующее
chat-viewer-copy = Копировать
chat-viewer-download = Скачать
chat-viewer-copied = Изображение скопировано
chat-viewer-position = { $index } / { $total }
chat-asset-saved = Сохранено: { $name }
chat-asset-save-failed = Не удалось сохранить файл: { $error }
chat-asset-no-save-dialog = Не удалось открыть диалог сохранения
chat-asset-copy-failed = Не удалось скопировать в буфер обмена

chat-open-message-text = Открыть сообщение целиком как текстовый файл
chat-message-file-error = Не удалось сохранить сообщение как текстовый файл: { $error }
# Длинное сообщение, показанное как файл: число строк, переключатель, который
# разворачивает фрагмент на месте, и строки, которые видны только при открытии файла.
chat-message-lines = { $count ->
    [one] { $count } строка
    [few] { $count } строки
   *[other] { $count } строк
}
chat-message-show-more = Показать больше
chat-message-show-less = Показать меньше
chat-message-more-lines = { $count ->
    [one] ещё { $count } строка в файле
    [few] ещё { $count } строки в файле
   *[other] ещё { $count } строк в файле
}

## Карточка входа над полем ввода, когда агенту чата нужно войти в систему.
chat-sign-in-title = Вход в { $agent }
chat-sign-in-progress = Вход в { $agent }…
chat-sign-in-failed = Не удалось войти в { $agent }
chat-sign-in-open = Открыть страницу входа
chat-sign-in-cancel = Отмена
chat-sign-in-copy = Копировать код
chat-sign-in-code = Код
chat-sign-in-untrusted = Страница входа находится не на сайтах самого агента, поэтому не открыта: { $url }
chat-sign-in-cleared = Вход перестал ждать, поэтому вставленный для него текст удалён из поля сообщения.
chat-sign-in-paste = Вставьте { $label } в поле сообщения и нажмите Enter.

# Кнопка действия, у которой истекла ссылка, для чтения экранным диктором.
chat-button-expired = { $label }, истекло
# Подсказка кнопки действия, у которой истекла ссылка.
chat-button-expired-hint = Срок действия этой ссылки истёк

chat-home-title = Над чем будем работать?
chat-home-local = Этот компьютер
chat-home-here = Здесь
chat-home-worktree = Новое рабочее дерево
chat-home-hosts = Запустить на
chat-home-pair = Сопрячь другой компьютер…
chat-home-online = В сети
chat-home-base = От { $branch }
chat-home-main-checkout = Основная рабочая копия
chat-home-creating = Создание рабочего дерева…
chat-home-setup = Настройка рабочего дерева…
chat-home-setup-failed = Настройка рабочего дерева не завершена. Проверьте место назначения перед повтором.
chat-home-starting = Запуск { $agent }…
chat-home-sending = Отправка запроса…
chat-home-unavailable = Эта рабочая копия или чат недоступны на выбранном компьютере.
chat-home-launch-failed = Создано { $path }, но чат не запустился. { $reason }
chat-home-timeout = Время запуска истекло. Проверьте место назначения перед повторной отправкой.
chat-home-mode-mismatch = У нового чата другие разрешения. Ваш запрос остался здесь.
chat-home-permissions = Разрешения
chat-home-changing = Переключение на «{ $mode }»…
chat-home-cycle = Shift+Tab переключает режимы
chat-home-ci = Починить упавший CI
chat-home-fix = Разобраться и починить упавшие проверки CI для { $branch } на { $commit }.
chat-home-review = Ревью PR { $id }
chat-home-review-prompt = Сделать ревью pull request { $id } и подытожить находки здесь.
chat-home-handoff = Принять передачу дел
chat-home-continue = Прочитайте передачу #{ $id } командой `sheprd memory get { $id }` и продолжите с того места.
chat-home-recent = Недавние в { $repo }
chat-file-opening = Открытие…
chat-record-start = Запись
chat-record-stop = Остановить { $time }
chat-record-saving = Сохранение…
chat-record-saved = Запись сохранена
chat-record-failed = Ошибка записи
chat-record-reveal = Показать файл
chat-record-retry = Повторить запись
chat-file-outside = Открыть снаружи
chat-audio-play = Воспроизвести
chat-audio-pause = Пауза
chat-audio-error = Не удалось воспроизвести это аудио. Попробуйте открыть его снаружи.
chat-push-approval = Разрешить команде менять push-уведомления?
chat-push-approval-detail = Это затронет { $agent } в панели { $pane } на всех сопряжённых устройствах, включая запросы разрешений и ошибки. Запрос действует одну минуту.
chat-push-cancel = Отмена
chat-settings-mute-push = Отключить push-уведомления
chat-settings-unmute-push = Включить push-уведомления

chat-text-save = Сохранить
chat-text-saving = Сохранение…
chat-text-modified = Несохранённые изменения
chat-text-open-error = Не удалось открыть текстовый редактор.
chat-text-conflict = Файл изменился на диске. Скопируйте свои правки перед тем, как открыть его снова.
chat-text-save-error = Не удалось сохранить файл. { $error }
chat-text-edit-limit = Редактирование пропущено. Текст должен быть не длиннее 128 КиБ и не содержать нулевых символов.
chat-text-close = Отменить несохранённые изменения?
chat-text-cancel = Продолжить редактирование
chat-text-discard = Отменить

chat-copy-link = Копировать ссылку на чат
chat-copy-link-done = Ссылка на чат скопирована
