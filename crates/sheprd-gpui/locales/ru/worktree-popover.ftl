# Всплывающее меню строки рабочего пространства в боковой панели: сетка плиток действий,
# обычные строки для более редких действий и опасное действие в конце. Строки,
# оканчивающиеся на «...», открывают диалог.

worktree-popover-new-worktree = Новое рабочее дерево
# Переключатель уведомлений рабочего пространства в заголовке: его доступное
# имя, затем короткое слово, которое он показывает.
worktree-popover-mute = Отключить уведомления
worktree-popover-unmute = Включить уведомления
worktree-popover-mute-button = Выкл. звук
worktree-popover-unmute-button = Вкл. звук
worktree-popover-fan-out = Разослать запрос...
# Открывает сравнение уже запущенного fan-out.
worktree-popover-fan-out-comparison = Сравнение fan-out...
worktree-popover-remove-project = Убрать из списка
worktree-popover-rename = Переименовать
# Переводит фокус на копию, в которую было телепортировано это рабочее пространство.
worktree-popover-go-to-teleported = Перейти к телепортированной копии
worktree-popover-clear-teleported = Снять отметку телепортации
worktree-popover-teleport = Телепортировать...
# Возвращает работу на хост, с которого она была телепортирована.
worktree-popover-teleport-back = Телепортировать обратно
worktree-popover-close = Закрыть
# Закрывает рабочее пространство вместе со связанными рабочими деревьями, которыми оно управляет.
worktree-popover-close-group = Закрыть группу
worktree-popover-checkpoints = История рабочего дерева…
worktree-popover-note = Заметка...
worktree-popover-orchestrator = Задачи и pull request'ы
worktree-popover-open-worktree = Открыть рабочее дерево...
worktree-popover-sandbox-images = Собрать образы песочницы
worktree-popover-run-script = Запустить скрипт
worktree-popover-run-setup-script = Запустить скрипт настройки
worktree-popover-expand-group = Развернуть группу
worktree-popover-collapse-group = Свернуть группу
worktree-popover-delete-worktree = Удалить рабочую копию рабочего дерева

# Подписи плиток, короче там, где иконка уже говорит остальное.
worktree-popover-tile-new-worktree = Новое
worktree-popover-tile-rename = Переименовать
worktree-popover-tile-close = Закрыть
worktree-popover-tile-close-group = Закрыть группу

# Почему быстрый запуск нового рабочего дерева не нашёл, от чего ответвиться.
worktree-popover-new-disconnected = Нет подключения, поэтому рабочее дерево создать нельзя
worktree-popover-new-no-workspace = Нет рабочего пространства в фокусе, от которого можно создать рабочее дерево
worktree-popover-not-git = Это рабочее пространство не является репозиторием Git
worktree-popover-new-main-closed = Откройте основную рабочую копию этого репозитория, чтобы создать рабочее дерево
worktree-popover-new-detached = В этой рабочей копии нет ветки, от которой можно начать рабочее дерево

# Почему быстрое открытие или удаление рабочего дерева не может ничего сделать.
worktree-popover-change-disconnected = Нет подключения, поэтому рабочее дерево нельзя изменить
worktree-popover-no-workspace = Нет рабочего пространства в фокусе
worktree-popover-open-main-closed = Откройте основную рабочую копию этого репозитория, чтобы открыть рабочее дерево
worktree-popover-main-checkout = Удалить можно только связанное рабочее дерево, но не основную рабочую копию

worktree-popover-note-unavailable = Заметки сохраняются для рабочих копий Git с веткой

# Сборка образов облачной песочницы репозитория.
worktree-popover-images-no-checkout = У этого репозитория нет рабочей копии, из которой можно собрать образ
worktree-popover-images-failed = Не собрано: { $error }
# $repository — имя репозитория; $providers — облачные провайдеры,
# например «Docker и Railway».
worktree-popover-images-building = Сборка образов { $repository } для { $providers }; прогресс показан в «Настройки > Облачные устройства»
# Два имени в списке.
worktree-popover-and = { $first } и { $second }
worktree-popover-backend = Бэкенд · { $backend }
worktree-popover-mixed = Смешанный
# Уведомление во всплывающем окне рабочего пространства, чья папка — основная
# рабочая копия репозитория, в которой уже работает другое рабочее пространство; $workspace — его имя.
worktree-popover-shared-checkout-title = Общая рабочая копия
worktree-popover-shared-checkout = Это рабочее пространство работает в той же папке, что и { $workspace }: оба видят одни и те же файлы, индекс и ветку.
# То же уведомление, когда агенты работают в обоих одновременно.
worktree-popover-shared-checkout-contended = Агенты работают здесь и в { $workspace } одновременно, в одной и той же папке: их изменения и коммиты могут перезаписывать друг друга.
# Кнопка уведомления: открывает диалог нового рабочего дерева, чтобы работа
# получила собственную папку.
worktree-popover-shared-checkout-fix = Новое рабочее дерево…

worktree-popover-protect = Защитить от очистки
worktree-popover-allow-cleanup = Разрешить очистку
worktree-popover-tile-delete-worktree = Удалить
worktree-popover-copy-branch = Копировать имя ветки
worktree-popover-copied = Имя ветки скопировано
worktree-popover-protected = { $branch } защищена: очистка после слияния её не трогает
worktree-popover-unprotected = { $branch } можно очистить после слияния её pull request
worktree-popover-protect-too-long = Это рабочее дерево нельзя защитить: имя репозитория или ветки слишком длинное, или защищено уже 512 рабочих деревьев
worktree-popover-move-to-group = Переместить в группу…
