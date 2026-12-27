# Меню панели: правый клик по панели или строке её агента в боковой панели,
# а также страницы переименования, перемещения, перемещения на другое устройство и процессов.

pane-menu-rename = Переименовать панель
pane-menu-split-right = Разделить вправо
pane-menu-split-down = Разделить вниз
pane-menu-swap = Поменять местами с панелью в фокусе
# Вкладка панели увеличена; этот пункт выключает увеличение.
pane-menu-unzoom = Выйти из режима увеличения
pane-menu-zoom = Увеличить
pane-menu-move-to-new-tab = Переместить в новую вкладку
pane-menu-move-to-new-workspace = Переместить в новое рабочее пространство
# Открывает список всех мест, куда можно переместить панель.
pane-menu-move-to = Переместить в…
pane-menu-move-right = Переместить вправо
pane-menu-move-left = Переместить влево
pane-menu-move-up = Переместить вверх
pane-menu-move-down = Переместить вниз
pane-menu-edit-scrollback = Открыть буфер прокрутки в редакторе
# Сейчас правые клики доходят до программы панели; этот пункт возвращает их этому меню.
pane-menu-right-click-menu = Открывать это меню правым кликом
pane-menu-right-click-pane = Передавать правые клики панели
pane-menu-processes = Процессы
pane-menu-close = Закрыть

pane-menu-rename-placeholder = Имя панели (пустое значение очищает)
pane-menu-rename-title = Переименовать панель
pane-menu-rename-hint = Оставьте пустым, чтобы убрать пользовательскую метку.
pane-menu-cancel = Отмена
pane-menu-renaming = Переименование...
pane-menu-rename-submit = Переименовать

# Выбор места для перемещения.
pane-menu-moving = Перемещение панели…
pane-menu-move-heading = Переместить панель в
pane-menu-new-tab = Новая вкладка
pane-menu-new-workspace = Новое рабочее пространство

# Перемещение панели на другое устройство. $device — имя устройства.
pane-menu-carry-session-only = Только сеанс агента
pane-menu-carry-new-worktree = Новое рабочее дерево
pane-menu-carry-checking = Проверка сеанса агента и домашнего каталога…
pane-menu-carry-failed = Не удалось переместить панель: { $error }
# $destination — устройство и место, куда переместилась панель.
pane-menu-carry-moved = Перемещено в { $destination }
# $first — первое предупреждение из teleport.ftl (teleport-warning-*).
pane-menu-carry-moved-warnings = { $count ->
        [one] Перемещено в { $destination } с предупреждением: { $first }
        [few] Перемещено в { $destination } с { $count } предупреждениями: { $first }
       *[other] Перемещено в { $destination } с { $count } предупреждениями: { $first }
    }
pane-menu-carry-title = Переместить панель в { $destination }
pane-menu-carry-reviewing = Проверка места назначения и программы панели…
pane-menu-carry-move = Переместить
# $directory — рабочий каталог агента на другом устройстве.
pane-menu-carry-session-cwd = Новое рабочее пространство в { $directory }
pane-menu-carry-session-note = Перемещается только сеанс агента. Файлы не копируются.
pane-menu-carry-closes = Панель здесь закроется, как только она запустится там.
pane-menu-carry-branch = Ветка { $branch }, в новом рабочем дереве
pane-menu-carry-branch-in-use = Новая ветка от { $branch }, которая там используется
pane-menu-carry-branch-commit = Новая ветка от этого коммита
# $checkout — рабочее пространство на другом устройстве.
pane-menu-carry-tab-fast-forward = Новая вкладка в { $checkout }, сначала перемотанная вперёд до этого коммита
pane-menu-carry-tab = Новая вкладка в { $checkout }
# $repository — имя репозитория.
pane-menu-carry-into = В { $repository }
# Что содержит рабочая копия и что будет скопировано при перемещении.
pane-menu-carry-state = { $unpushed ->
        [one] { $unpushed } неотправленный коммит
       *[other] неотправленных коммитов: { $unpushed }
    }, { $changed ->
        [one] { $changed } изменённый файл
       *[other] изменённых файлов: { $changed }
    }, неотслеживаемых: { $untracked }
pane-menu-carry-copied = Изменения копируются: эта рабочая копия их сохранит. Панель здесь закроется, как только она запустится там.
pane-menu-carry-starting = Запуск
pane-menu-carry-keeps-going = Закрытие этого меню не остановит перемещение.
pane-menu-carry-moving = Перемещение…
pane-menu-carry-close = Закрыть

# Процессы внутри панели.
pane-menu-processes-title = Процессы
# $pane — пользовательская метка панели.
pane-menu-processes-in = Процессы в { $pane }
# Доля CPU и память всех процессов, например «4.2% · 120 MB».
pane-menu-processes-total = { $cpu } · { $memory }
pane-menu-processes-megabytes = { $size } МБ
pane-menu-processes-gigabytes = { $size } ГБ
pane-menu-processes-listing = Получение списка процессов…
# Отмечает процесс, который показывает терминал панели.
pane-menu-processes-foreground = на переднем плане
pane-menu-processes-hidden = ещё не показано: { $count }
pane-menu-processes-ending = Завершение процессов…
pane-menu-processes-end = { $count ->
        [0] Завершить процесс…
        [one] Завершить { $count } процесс…
        [few] Завершить { $count } процесса…
       *[other] Завершить { $count } процессов…
    }
pane-menu-processes-confirm-title = { $count ->
        [one] Завершить { $count } процесс?
        [few] Завершить { $count } процесса?
       *[other] Завершить { $count } процессов?
    }
pane-menu-processes-pid = pid { $pid }
pane-menu-processes-confirm-note = Каждому будет предложено завершиться (SIGTERM), и они могут потерять несохранённую работу. Процессы, которые они запустили, продолжат работать, если их тоже не выбрать.
pane-menu-processes-cancel = Отмена
pane-menu-processes-confirm = { $count ->
        [1] Завершить процесс
        [one] Завершить { $count } процесс
        [few] Завершить { $count } процесса
       *[other] Завершить { $count } процессов
    }
# Что произошло с процессами, которые пользователь выбрал для завершения;
# каждое предложение показывается только когда его количество больше нуля.
pane-menu-processes-signalled = { $count ->
        [one] Процессу ({ $count }) отправлен запрос на завершение.
        [few] Процессам ({ $count }) отправлен запрос на завершение.
       *[other] Процессам ({ $count }) отправлен запрос на завершение.
    }
pane-menu-processes-exited = Уже завершились: { $count }.
pane-menu-processes-moved = Больше не под этой панелью, оставлены работать: { $count }.
pane-menu-processes-failed = Не удалось отправить сигнал: { $count }.
