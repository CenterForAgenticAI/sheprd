# Раздел «Порты» в панели активности: каждый TCP-порт, который слушает процесс
# пользователя этого компьютера, с кнопками открыть, приостановить, возобновить
# или остановить этот процесс.

local-ports-title = Порты
local-ports-summary = { $dev } dev · всего { $total }
local-ports-search = Фильтр по порту, процессу, рабочему пространству…
local-ports-search-clear = Очистить поиск
local-ports-no-match = Нет прослушиваемых портов, подходящих под этот фильтр.
local-ports-refresh = Обновить
# Вкладки фильтра области над таблицей портов.
local-ports-scope-smart = Умный вид
local-ports-scope-dev = Dev и сервисы
local-ports-scope-exposed = Открыты (LAN *)
local-ports-scope-apps = Приложения
local-ports-scope-system = Системные
# Заголовки столбцов таблицы и порядок сортировки.
local-ports-sort-port = Порт
local-ports-sort-cpu = CPU
local-ports-sort-memory = Память
local-ports-column-process = Процесс
local-ports-column-context = Рабочее пространство / путь
local-ports-column-uptime = Время работы
local-ports-column-actions = Действия
# Заголовки сворачиваемых групп в умном виде.
local-ports-group-apps = Приложения и фоновые процессы
local-ports-group-apps-hint = Не учитываются в счётчике значка
local-ports-collapsed-hint = По умолчанию свёрнуто
# Заголовок над слушателями, которые запускает операционная система и её службы,
# отдельно от собственных серверов пользователя.
local-ports-system = Система
local-ports-unsupported = Просмотр и отправка сигналов портам этого компьютера поддерживаются только в macOS или Linux.
local-ports-reading = Чтение портов этого компьютера…
local-ports-empty = На этом компьютере ничего не слушает подключения.
# $error — причина, по которой список не удалось прочитать.
local-ports-failed = Не удалось прочитать порты: { $error }
local-ports-paused = Приостановлено
local-ports-lan = LAN
# $workspace — имя рабочего пространства Herdr, чей терминал запустил процесс.
local-ports-workspace = Herdr: { $workspace }
# Резервные метки категории, когда у слушателя нет ни рабочего пространства, ни каталога не в корне.
local-ports-kind-dev = Локальный сервис
local-ports-kind-app = Приложение
local-ports-kind-system = Системный демон
local-ports-uptime-minutes = { $minutes } мин
local-ports-uptime-hours = { $hours } ч { $minutes } мин
local-ports-uptime-days = { $days } д { $hours } ч
local-ports-open = Открыть
local-ports-pause = Приостановить
local-ports-resume = Возобновить
local-ports-stop = Остановить
local-ports-copy = Скопировать
local-ports-copy-url = Скопировать URL
local-ports-copied = Скопировано в буфер обмена
# Правая панель инспектора для выбранного слушателя.
local-ports-inspector-close = Закрыть инспектор
local-ports-exposed-detail = Доступен в LAN ({ $address })
local-ports-local-only = Только локально
local-ports-details = Сведения о процессе
local-ports-field-bind = Адрес привязки
local-ports-field-pid = PID
local-ports-field-process = Процесс
local-ports-field-category = Категория
local-ports-field-directory = Каталог
local-ports-command = Командная строка
local-ports-report-stop = { $count ->
    [one] Остановлен { $count } процесс.
    [few] Остановлено { $count } процесса.
   *[other] Остановлено { $count } процессов.
}
local-ports-report-pause = { $count ->
    [one] Приостановлен { $count } процесс.
    [few] Приостановлено { $count } процесса.
   *[other] Приостановлено { $count } процессов.
}
local-ports-report-resume = { $count ->
    [one] Возобновлён { $count } процесс.
    [few] Возобновлено { $count } процесса.
   *[other] Возобновлено { $count } процессов.
}
local-ports-report-killed = { $count ->
    [one] { $count } процесс проигнорировал запрос на завершение и был принудительно остановлен.
    [few] { $count } процесса проигнорировали запрос на завершение и были принудительно остановлены.
   *[other] { $count } процессов проигнорировали запрос на завершение и были принудительно остановлены.
}
local-ports-report-gone = { $count ->
    [one] { $count } процесс уже завершился.
    [few] { $count } процесса уже завершились.
   *[other] { $count } процессов уже завершились.
}
local-ports-report-failed = { $count ->
    [one] { $count } процессу не удалось отправить сигнал.
    [few] { $count } процессам не удалось отправить сигнал.
   *[other] { $count } процессам не удалось отправить сигнал.
}

# Вопрос перед остановкой или приостановкой процессов из раздела «Порты»
# или из `sheprd ports stop|pause`.
local-ports-confirm-stop-title = { $count ->
    [1] Остановить этот процесс?
    [one] Остановить { $count } процесс?
    [few] Остановить { $count } процесса?
   *[other] Остановить { $count } процессов?
}
local-ports-confirm-pause-title = { $count ->
    [1] Приостановить этот процесс?
    [one] Приостановить { $count } процесс?
    [few] Приостановить { $count } процесса?
   *[other] Приостановить { $count } процессов?
}
local-ports-confirm-stop-note = Каждому будет отправлен запрос на завершение, а если через несколько секунд он всё ещё работает — он будет принудительно остановлен. Несохранённая работа в нём может быть потеряна.
local-ports-confirm-pause-note = Каждый сохранит свой порт, но перестанет отвечать, пока вы его не возобновите.
# $process — имя процесса, $address — где он слушает (*:3000).
local-ports-confirm-row = { $process } (pid { $pid }) на { $address }
local-ports-confirm-cancel = Отмена
local-ports-confirm-stop = Остановить
local-ports-confirm-pause = Приостановить
