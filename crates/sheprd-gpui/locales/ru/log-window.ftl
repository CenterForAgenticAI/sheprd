# Окно логов: собственный лог приложения и, когда работают автоматизации,
# лог демона автоматизаций каждого хоста. Сами записи логов не переводятся.

log-window-title = Логи
log-window-search-placeholder = Поиск, namespace:sheprd_gpui target:terminal_painter
# Кнопка меню минимального уровня; $level — уровень лога, например INFO, без изменений.
log-window-minimum = Минимум: { $level } v
log-window-minimum-menu = Минимальный уровень
log-window-pause = Пауза
log-window-resume = Продолжить слежение
log-window-copy = Скопировать
log-window-working = Выполняется...
log-window-export = Экспорт...
log-window-entries = Записи лога
log-window-empty = Подходящих записей нет.
# Строка состояния. $path — куда сохранён файл лога приложения.
log-window-saved = Сохранено в { $path }. Проверьте перед отправкой.
log-window-not-saved = Не сохранено: нет каталога состояния. Проверьте перед отправкой.
log-window-choose-destination = Выберите, куда экспортировать...
log-window-preparing-clipboard = Подготовка буфера обмена...
log-window-export-cancelled = Экспорт отменён.
log-window-no-save-dialog = Не удалось открыть диалог сохранения.
log-window-copied = Отфильтрованные логи скопированы. Проверьте перед отправкой.
log-window-exported = Отфильтрованные логи экспортированы. Проверьте перед отправкой.
log-window-export-failed = Не удалось экспортировать: { $error }
log-window-unreadable = Не удалось прочитать логи: { $error }
# Какой лог показывается: собственный приложения или демона автоматизаций хоста.
log-window-source = Источник
log-window-source-app = Приложение
log-window-source-automations = Автоматизации на { $host }
log-window-reading = Чтение…
# $source — log-window-source-automations.
log-window-automations-off = { $source } · не читается, пока автоматизации выключены
log-window-log-tail = { $source } · конец более длинного лога
log-window-log-whole = { $source } · весь лог
log-window-host-unreadable = Не удалось прочитать { $host }: { $error }
# Строка состояния: показано строк, отброшено записей, идёт ли слежение,
# и $status — одно из сообщений состояния выше.
log-window-summary-live = Показано: { $shown } | Отброшено: { $dropped } | LIVE | { $status }
log-window-summary-paused = Показано: { $shown } | Отброшено: { $dropped } | ПАУЗА | { $status }
