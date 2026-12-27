# Диалоги из всплывающего меню строки рабочего пространства: переименование,
# новое и открытие рабочего дерева, новая вкладка и рабочее пространство,
# заметка, закрытие и удаление. $workspace, $host и $branch — имена;
# $machine — новая облачная машина, например «новая песочница Docker».

workspace-dialog-rename-title = Переименовать рабочее пространство
workspace-dialog-rename = Переименовать
workspace-dialog-rename-note = Измените метку рабочего пространства.
workspace-dialog-new-worktree-title = Новое рабочее дерево
workspace-dialog-open-worktree-title = Открыть рабочее дерево
workspace-dialog-open = Открыть
workspace-dialog-new-tab-title = Новая вкладка
workspace-dialog-new-tab-note = Назовите вкладку или оставьте предложенное имя, чтобы Herdr пронумеровал её.
workspace-dialog-new-workspace-title = Новое рабочее пространство
workspace-dialog-new-workspace-note = Назовите рабочее пространство или оставьте предложенное имя, чтобы Herdr назвал его.
workspace-dialog-note-title = Заметка
workspace-dialog-note-note = Напоминание хранится только в этом приложении, для этой рабочей копии и ветки. Сохраните пустым, чтобы удалить.
workspace-dialog-save = Сохранить
workspace-dialog-force-delete-title = Принудительно удалить рабочую копию?
workspace-dialog-force-remove = Удалить принудительно
workspace-dialog-delete-title = Удалить рабочую копию рабочего дерева?
workspace-dialog-remove = Удалить
workspace-dialog-create = Создать
# Создаёт рабочее дерево или рабочее пространство на другом хосте.
workspace-dialog-create-on = Создать на { $host }
workspace-dialog-create-in = Создать в { $machine }
workspace-dialog-cancel = Отмена
# Кнопка отправки, пока демон работает.
workspace-dialog-waiting = Ожидание...
# Что читает экранный диктор для кнопки отправки, пока демон работает.
workspace-dialog-waiting-spoken = Ожидание

# Новое рабочее пространство на другом хосте.
workspace-dialog-opens-on = Открывает основную рабочую копию репозитория на { $host }.
workspace-dialog-opens-on-clone = Открывает основную рабочую копию репозитория на { $host }, сначала клонируя репозиторий туда.
workspace-dialog-opens-in = Создаёт { $machine }, клонирует туда репозиторий и открывает его.

workspace-dialog-close-note = { $count ->
        [one] Закрывает { $count } рабочее пространство и завершает его запущенные терминалы. Файлы рабочей копии и ветки не удаляются.
        [few] Закрывает { $count } рабочих пространства и завершает их запущенные терминалы. Файлы рабочей копии и ветки не удаляются.
       *[other] Закрывает { $count } рабочих пространств и завершает их запущенные терминалы. Файлы рабочей копии и ветки не удаляются.
    }

# Новое рабочее дерево. $base — ветка или коммит, от которого оно начинается, например HEAD.
workspace-dialog-name = Имя
workspace-dialog-branch = Ветка
# Подпись выпадающего списка выбора коммита, от которого начинается новая ветка.
workspace-dialog-base = База
workspace-dialog-creates-on = Создаёт рабочее дерево от { $base } на { $host }, не предоставляя доверие репозиторию:
workspace-dialog-creates-on-clone = Создаёт рабочее дерево от { $base } на { $host }, сначала клонируя туда репозиторий, не предоставляя доверие репозиторию:
workspace-dialog-creates-in = Создаёт { $machine } и рабочее дерево от { $base } там, сначала клонируя репозиторий, не предоставляя доверие репозиторию:
workspace-dialog-creates-here = Создаёт эту папку от { $base }, не предоставляя доверие репозиторию:
# Куда попадёт рабочая копия, до ввода ветки или когда папка неизвестна.
workspace-dialog-daemon-names = Демон назовёт рабочую копию.
workspace-dialog-daemon-chooses = Демон выберет рабочую копию.
workspace-dialog-host-chooses = Демон { $host } выберет рабочую копию.
workspace-dialog-its-daemon-chooses = Его демон выберет рабочую копию.

# Удаление рабочей копии рабочего дерева.
workspace-dialog-merged = Запрос на слияние №{ $number } был слит.
workspace-dialog-force-removes = Это принудительно удалит папку рабочей копии:
workspace-dialog-removes = Это удалит папку рабочей копии:
workspace-dialog-path-pending = Ожидание, пока демон назовёт рабочую копию...
workspace-dialog-force-note = Изменённые и неотслеживаемые файлы, включая содержимое подмодулей, будут удалены. Ветка не удаляется. Рабочее пространство Herdr будет закрыто.
workspace-dialog-delete-note = Ветка не удаляется. Рабочее пространство Herdr будет закрыто.
workspace-dialog-archive-checking = Проверка наличия скрипта архивации...
workspace-dialog-archive-failed = Не удалось запустить скрипт архивации: { $error }
workspace-dialog-archive-trusted = Сначала в новой вкладке запустится скрипт архивации репозитория. Рабочая копия будет удалена только если он завершится успешно.
workspace-dialog-archive-untrusted = В репозитории есть скрипт архивации. Его можно просмотреть до запуска.

# $status описывает, что делает отправка на другой хост, на английском.
workspace-dialog-job-waiting = { $status } Закрытие этого окна не отменит действие.
workspace-dialog-daemon-waiting = Ожидание демона. Закрытие этого окна не отменит действие.

workspace-dialog-remove-failed = Удаление рабочего дерева: { $error }
workspace-dialog-unexpected = Неожиданный ответ демона. Проверьте текущее состояние рабочего пространства перед повторной попыткой.
workspace-dialog-setup-failed = Не удалось запустить скрипт настройки: { $error }
workspace-dialog-removing = Удаление рабочей копии…
# $seconds — сколько секунд длилось удаление, целое число.
workspace-dialog-removing-elapsed = { $seconds } с
workspace-dialog-removing-note = Другие действия с рабочим пространством ждут, пока Git закончит. Закрытие этого окна не отменит действие.
workspace-dialog-backend = Бэкенд
workspace-dialog-backend-t3 = T3 Code
workspace-dialog-t3-pair = T3 Code откроет тред в этой рабочей копии. Выполните сопряжение на выбранном хосте командой sheprd-t3 pair --token-file ~/.sheprd-t3-token.

workspace-dialog-shared-worktree = «{ $workspace }» тоже использует это рабочее дерево. При удалении файлы пропадут для обоих рабочих пространств.
workspace-dialog-shared-worktrees = { $count } других рабочих пространств используют это рабочее дерево. При удалении файлы пропадут для всех них.
workspace-dialog-archive-none = Проверено: скрипт архивации не найден.
workspace-dialog-backend-herdr = Herdr
workspace-dialog-backend-checking = Проверка доступных бэкендов…
workspace-dialog-herdr-fallback = Используется Herdr 1, потому что Herdr 2 недоступен на этом компьютере.
workspace-dialog-no-backend = На выбранном хосте нет доступного бэкенда.
