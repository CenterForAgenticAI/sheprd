# Почему перенос Teleport (рабочее дерево, вкладки и агенты на другой
# компьютер) не завершился. $host — имя компьютера, $path — папка на нём,
# $branch — ветка Git, $agent — имя агента, например Claude Code. $error —
# причина сбоя.

# $step — этап переноса, на котором произошла ошибка.
error-remote-teleport-script = { $step ->
    [discover] не удалось найти подходящие репозитории: { $error }
    [review] не удалось проверить перенос: { $error }
    [clone] не удалось скопировать репозиторий на место назначения: { $error }
    [open] не удалось открыть репозиторий на месте назначения: { $error }
    [handoff] не удалось запросить у агентов заметки для передачи: { $error }
    [capture] не удалось зафиксировать коммиты и изменения: { $error }
    [transfer] не удалось перенести изменения на место назначения: { $error }
    [fetch] не удалось получить ветку на месте назначения: { $error }
    [create-worktree] не удалось создать рабочее дерево на месте назначения: { $error }
    [restore] не удалось восстановить незафиксированные изменения: { $error }
    [tabs] не удалось воссоздать вкладки: { $error }
    [retire] не удалось остановить программы в исходном рабочем пространстве: { $error }
    [credentials] не удалось установить учётные данные GitHub на месте назначения: { $error }
    [sessions] не удалось перенести сессии агентов: { $error }
   *[launch] не удалось запустить программы: { $error }
}
# $step — этап переноса, скрипт которого вывел неожиданные данные.
error-remote-teleport-decode = { $step ->
    [discover] не удалось найти подходящие репозитории: неожиданный вывод
    [review] не удалось проверить перенос: неожиданный вывод
    [clone] не удалось скопировать репозиторий на место назначения: неожиданный вывод
    [open] не удалось открыть репозиторий на месте назначения: неожиданный вывод
    [handoff] не удалось запросить у агентов заметки для передачи: неожиданный вывод
    [capture] не удалось зафиксировать коммиты и изменения: неожиданный вывод
    [transfer] не удалось перенести изменения на место назначения: неожиданный вывод
    [fetch] не удалось получить ветку на месте назначения: неожиданный вывод
    [create-worktree] не удалось создать рабочее дерево на месте назначения: неожиданный вывод
    [restore] не удалось восстановить незафиксированные изменения: неожиданный вывод
    [tabs] не удалось воссоздать вкладки: неожиданный вывод
    [retire] не удалось остановить программы в исходном рабочем пространстве: неожиданный вывод
    [credentials] не удалось установить учётные данные GitHub на месте назначения: неожиданный вывод
    [sessions] не удалось перенести сессии агентов: неожиданный вывод
   *[launch] не удалось запустить программы: неожиданный вывод
}
# $step — этап переноса, команда tmux которого завершилась ошибкой; $error — сообщение tmux.
error-remote-teleport-tmux = { $step ->
    [discover] не удалось найти подходящие репозитории в tmux: { $error }
    [review] не удалось проверить перенос в tmux: { $error }
    [clone] не удалось скопировать репозиторий на место назначения в tmux: { $error }
    [open] не удалось открыть репозиторий на месте назначения в tmux: { $error }
    [handoff] не удалось запросить у агентов заметки для передачи в tmux: { $error }
    [capture] не удалось зафиксировать коммиты и изменения в tmux: { $error }
    [transfer] не удалось перенести изменения на место назначения в tmux: { $error }
    [fetch] не удалось получить ветку на месте назначения в tmux: { $error }
    [create-worktree] не удалось создать рабочее дерево на месте назначения в tmux: { $error }
    [restore] не удалось восстановить незафиксированные изменения в tmux: { $error }
    [tabs] не удалось воссоздать вкладки в tmux: { $error }
    [retire] не удалось остановить программы в исходном рабочем пространстве в tmux: { $error }
    [credentials] не удалось установить учётные данные GitHub на месте назначения в tmux: { $error }
    [sessions] не удалось перенести сессии агентов в tmux: { $error }
   *[launch] не удалось запустить программы в tmux: { $error }
}
error-remote-teleport-unsupported-host = Teleport поддерживает только локальную сессию, SSH-хост или облачное устройство; пользовательские сокеты и конечные точки WSL не поддерживаются
error-remote-teleport-development-session = Скрипты хоста не могут подключиться к сеансу разработки (--dev)
error-remote-teleport-workspace-gone = Рабочее пространство больше не открыто на своём хосте
# $program — программа во вкладке tmux, $host — хост, на котором она запущена.
error-remote-teleport-arguments-joined = Аргументы { $program } во вкладке tmux нельзя точно прочитать на { $host }; завершите её или запустите снова после переноса
error-remote-teleport-core-missing = Herdr 2 не запущен на { $host }, где должна открыться работа
# $agent — агент, который не может подтвердить возобновление в tmux или принять промпт передачи; $host — хост назначения.
error-remote-teleport-tmux-handoff-unavailable = { $agent } не может подтвердить возобновлённую сессию в tmux на { $host }, и на этом хосте нет агента, который мог бы принять заметку передачи
error-remote-teleport-tmux-missing = tmux недоступен на { $host }, где должна открыться работа
# $panes — число панелей во вкладке, $most — максимум панелей во вкладке Herdr 2.
error-remote-teleport-tab-too-large = Вкладку из { $panes } панелей нельзя открыть в Herdr 2: в одной вкладке поддерживается не более { $most }
error-remote-teleport-pane-gone = Панель больше не открыта на своём хосте
error-remote-teleport-repository-not-open = Репозиторий не открыт на { $host }
error-remote-teleport-source-moved = Рабочая копия здесь изменилась после проверки; проверьте перенос ещё раз
error-remote-teleport-outside-checkout = Панель находится в { $path }, вне рабочей копии этого пространства; сначала вернитесь в неё
error-remote-teleport-destination-directory-missing = Каталог { $path } отсутствует на месте назначения; создайте его там перед переносом (файлы не копируются)
error-remote-teleport-outside-home = Панель находится в { $path }, вне домашнего каталога хоста; переносить можно только пути относительно домашнего каталога
error-remote-teleport-session-agent-working = Агент работает. Перенесите его, когда он будет простаивать.
error-remote-teleport-session-cwd-unavailable = Не удалось прочитать рабочий каталог панели
error-remote-teleport-session-not-started = { $program } не запустился на { $host }; панель здесь продолжает работать
error-remote-teleport-session-program-missing = { $program } не установлен на { $host }; перенос только сессии требует того же агента
error-remote-teleport-session-required = Без репозитория Git можно переносить только агента с переносимой сессией
# $workspace — ID рабочего пространства, открытого переносом на месте назначения.
error-remote-teleport-session-workspace-left-behind = { $error }; не удалось закрыть новое рабочее пространство { $workspace }
error-remote-teleport-source-session-changed = Сессия или каталог панели изменились после проверки; проверьте перенос ещё раз
error-remote-teleport-worker-stopped = Рабочий процесс этого переноса остановился до завершения
error-remote-teleport-space-gone = Пространство больше не открыто на { $host }
error-remote-teleport-space-changed = В пространстве { $path } есть незафиксированные изменения; сначала зафиксируйте или спрячьте их там
error-remote-teleport-space-diverged = Пространство находится на ветке { $branch }, которую не продолжают коммиты этой панели
error-remote-teleport-left-behind = { $error }; не удалось удалить новое рабочее дерево в { $path }
# $reference — ссылка Git, например хеш коммита или имя ветки.
error-remote-teleport-no-commit = { $reference } не указывает на коммит в источнике
error-remote-teleport-detached-head = Рабочая копия не находится на ветке (detached HEAD)
error-remote-teleport-branch-diverged = Ветка { $branch } уже существует на месте назначения и содержит коммиты, которых нет в этой рабочей копии
error-remote-teleport-branch-checked-out = Ветка { $branch } уже извлечена на месте назначения в { $path }
error-remote-teleport-session-missing = Файл сессии для { $agent } не найден на исходном хосте
error-remote-teleport-local-file = Не удалось использовать локальный временный файл
error-remote-teleport-invalid-token = GitHub CLI вернул неожиданный токен
error-remote-teleport-cancelled = Перенос Teleport отменён

error-remote-teleport-ignored-files = Неверный список игнорируемых файлов или размер передачи

error-remote-teleport-unattended-arguments = { $program } запущен с дополнительными аргументами, которые перейдут на { $host }. Это решает человек в окне телепортации.
error-remote-teleport-unattended-asker = Чат, который попросил о перемещении, не переместится, и продолжить там работу будет некому.
error-remote-teleport-unattended-command = { $program } запустится заново на { $host }. Это решает человек в окне телепортации.
error-remote-teleport-unattended-github = { $host } не может подключиться к репозиторию на GitHub.
error-remote-teleport-unattended-history = { $program } потеряет свою беседу на { $host }.
error-remote-teleport-unattended-missing = { $program } не установлен на { $host }.
error-remote-teleport-unattended-name = На { $host } совпадает только имя репозитория, это может быть другой проект.
error-remote-teleport-unattended-reclaim = На { $host } осталась рабочая копия, из которой ушла эта работа, и перемещение заменит её. Это решает человек в окне телепортации.
error-remote-teleport-unattended-several = На { $host } подходит несколько репозиториев. Человек выбирает один из них в окне телепортации.
error-remote-teleport-unattended-token = На { $host } нужно скопировать токен GitHub. Это решает человек в окне телепортации.
error-remote-teleport-unattended-terminal-agent = { $program } работает в терминале и запустился бы на { $host }, но Sheprd не может точно узнать, с какими параметрами он был запущен. Это решает человек в окне телепортации.
