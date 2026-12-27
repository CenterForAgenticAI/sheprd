# Вкладка Review: изменения рабочей копии, заметки к строкам и отправка
# заметок агенту.

review-title = Просмотр изменений
# $agent — имя агента, как он его сообщает.
review-notes-go-to = Заметки отправляются в { $agent }
review-notes-go-to-agent = Заметки отправляются агенту
review-no-agent = В этом рабочем пространстве нет агента; заметки можно скопировать
# Перед кнопкой базовой ветки: "feature against [main ▾]". $branch — ветка,
# которую просматривают.
review-against = { $branch } относительно
review-reading = Чтение…
review-reading-changes = Чтение изменений…
review-find = Найти в изменениях
review-hide-whitespace = Скрыть изменения пробелов
review-layout-unified = Единый
review-layout-split = Рядом
review-scope-uncommitted = Не закоммиченные
review-scope-branch = Ветка
review-no-uncommitted = Нет незакоммиченных изменений
review-no-branch-changes = В этой ветке нет изменений

# Список базовых веток.
review-automatic = Автоматически
review-current = Текущая
review-reading-branches = Чтение веток…
# Кнопка базы до того, как база найдена.
review-choose-base = выбрать базу

# Плейсхолдеры полей вкладки.
review-describe = Опишите изменение…
review-filter = Фильтр файлов…
review-find-placeholder = Найти в изменениях…

# Список изменённых файлов.
review-changed-files = Изменённые файлы
review-hide-viewed = Скрыть просмотренные
review-files-changed = { $count ->
    [one] Изменён { $count } файл
   [few] Изменено файла: { $count }
   *[other] Изменено файлов: { $count }
}

# Заголовок файла и строка, обозначающая его строки.
review-viewed = Просмотрено
review-status-added = новый
review-status-deleted = удалён
review-status-renamed = переименован
review-status-untracked = неотслеживаемый
review-binary = Двоичный файл не показан
# $added и $removed — счётчики со знаком, например +120 и −4.
review-large-change = Большое изменение не показано: { $added } { $removed } строк
review-large-file = Большой файл не показан
review-load-diff = Загрузить diff
review-try-again = Попробовать снова
review-cut-short = { $count ->
    [one] Обрезано после { $count } строки
    [few] Обрезано после { $count } строк
   *[other] Обрезано после { $count } строк
}
review-no-lines = Нет изменений для отображения
review-unreadable-change = Не удалось прочитать изменение
review-unreadable-file = Не удалось прочитать файл
review-unreadable-not-file = Не обычный файл
review-unreadable-too-large = Слишком большой для отображения
# Неизменённые строки, свёрнутые между двумя фрагментами.
review-more-lines = { $count ->
    [one] ↕ ещё { $count } строка
   [few] ↕ ещё строки: { $count }
   *[other] ↕ ещё строк: { $count }
}

# Поиск по изменениям. $current — показанное совпадение, $count — сколько найдено;
# $capped равно yes, когда поиск перестал считать.
review-search-none = Совпадений нет
review-search-count = { $capped ->
    [yes] { $current } из { $count }+
   *[no] { $current } из { $count }
}

# Панель заметок.
review-notes = Заметки
review-notes-empty = Нажмите на строку или имя файла, чтобы оставить заметку о том, что нужно изменить.
review-save-note = Сохранить заметку
review-add-note = Добавить заметку
review-withdraw = Отозвать
review-copy = Копировать
review-clear-sent = Очистить отправленные
# К чему относится заметка: $place — путь и строка, например src/lib.rs:3.
review-note-place-removed = { $place } (удалено)
review-note-sent = { $place } · отправлено

# Всплывающие сообщения.
review-no-checkout = Нет локальной рабочей копии для просмотра
review-no-workspace = Сначала откройте рабочее пространство
review-too-many-tabs = Открыто слишком много вкладок
review-notes-full = Очистите отправленные заметки или удалите часть, прежде чем добавлять новые
review-note-empty = Сначала напишите, что нужно изменить
review-send-pending = Предыдущие заметки ещё ожидают доставки
review-withdraw-late = Агент уже получил эти заметки
review-withdrawn = Заметки отозваны
review-notes-copied = Заметки скопированы
review-copied = Скопировано в буфер обмена
review-open-in-editor = Открыть в редакторе
# $path — полный путь к файлу.
review-file-gone = { $path } больше нет в рабочей копии
review-path-copied = Путь скопирован
review-hunk-copied = Фрагмент скопирован
