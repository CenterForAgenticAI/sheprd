# Панель активности > Память: просмотр, создание, изменение, закрепление и
# удаление памяти агента репозитория, общей для рабочих деревьев, терминалов и чатов.

memory-title = Память
memory-refresh = Обновить
memory-reading = Чтение памяти…
memory-empty-repos = Откройте локальное рабочее пространство Git, чтобы просматривать и редактировать память его репозитория.
memory-empty-entries = Нет записей памяти, подходящих под этот вид.
memory-empty-select = Выберите запись или нажмите +, чтобы добавить новую.
memory-search = Фильтр записей…
memory-new-button = Новая
memory-back = Назад

# Навигация слева
memory-rail-views = Виды
memory-rail-pinned = Все закреплённые
memory-rail-handoffs = Передачи по веткам
memory-rail-repositories = Репозитории
memory-rail-repo-wide = Весь репозиторий
memory-rail-focused = в фокусе

# Фильтры и метки типов
memory-kind-all = Все
memory-kind-fact = Факт
memory-kind-gotcha = Подводный камень
memory-kind-command = Команда
memory-kind-decision = Решение
memory-kind-preference = Предпочтение
memory-kind-handoff = Передача

# Метаданные и значки записей
memory-entry-id = #{ $id }
memory-entry-details-badge = +подробности
memory-entry-uses = { $count ->
    [one] { $count } использование
    [few] { $count } использования
   *[other] { $count } использований
}
memory-entry-used = использовано { $ago }
memory-entry-updated = обновлено { $ago }
memory-entry-created = создано { $ago }
memory-repo-stats = { $total } / { $max } · закреплено { $pinned } / { $maxPinned }

# Панель редактора
memory-tab-entry = Запись #{ $id }
memory-tab-new = Новая запись
memory-tab-index = Индекс агента
memory-field-repository = Репозиторий
memory-field-kind = Тип
memory-field-scope = Область
memory-scope-repo = Весь репозиторий
memory-scope-branch = Только ветка
memory-field-branch = Ветка
memory-field-branch-placeholder = напр. feat/memory-ui
memory-field-name = Имя (необязательно)
memory-field-name-placeholder = slug в нижнем регистре, напр. test-commands
memory-field-text = Краткое описание
memory-field-text-placeholder = Одно-два предложения для списков и recall…
memory-field-details = Подробности (необязательно)
memory-field-details-placeholder = Более длинное объяснение, команды или оговорки…
memory-field-pinned = Закрепить запись (показывается первой каждому агенту, никогда не вытесняется)
memory-bytes-counter = { $used } / { $max } Б
memory-kb-counter = { $used } / { $max } КБ
memory-save = Сохранить
memory-create = Создать
memory-revert = Вернуть
memory-cancel = Отмена
memory-forget = Забыть #{ $id }
memory-pin = Закрепить
memory-unpin = Открепить

# Предпросмотр индекса агента
memory-index-heading = Точные строки `sheprd memory index` для { $repo } на { $branch } (закреплённые, передачи по веткам, затем недавние):
memory-index-heading-detached = Точные строки `sheprd memory index` для { $repo } (detached HEAD; закреплённые, затем недавние):
memory-index-empty = В индексе агента этого репозитория пока нечего показывать.
memory-index-budget = Показано { $shown } из { $total } · { $chars } / { $budget } символов

# Очистка передач слитых веток и toast отмены
memory-prune-banner = { $count ->
    [one] { $count } передача ветки относится к удалённой или слитой ветке.
    [few] { $count } передачи веток относятся к удалённым или слитым веткам.
   *[other] { $count } передач веток относятся к удалённым или слитым веткам.
}
memory-prune-action = Очистить передачи слитых веток
memory-undo-forgot-one = Забыта #{ $id }
memory-undo-forgot-many = { $count ->
    [one] Забыта { $count } передача слитой ветки
    [few] Забыто { $count } передачи слитой ветки
   *[other] Забыто { $count } передач слитых веток
}
memory-undo = Отменить

# Ошибки
memory-error-save = Не удалось сохранить память: { $error }
memory-error-delete = Не удалось удалить память: { $error }
memory-error-read = Не удалось прочитать память: { $error }
memory-error-branch-empty = Введите имя ветки или переключите область на «Весь репозиторий».
