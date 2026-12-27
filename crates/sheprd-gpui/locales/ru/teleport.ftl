# Teleport: перенос рабочего дерева, его вкладок и агентов на другой хост.
# Имена хостов, репозиториев, веток, вкладок и программ — данные, как и
# команды, которые выполняет место назначения.

teleport-title = Телепорт
# Под заголовком: $worktree — переносимое рабочее дерево, $host — где оно сейчас.
teleport-subtitle = { $project } · { $worktree } с { $host }
teleport-no-hosts = Других сохранённых хостов нет. Добавьте один в «Устройства» и попробуйте снова.
teleport-host-connected = Подключён
teleport-host-ssh = Не подключён; доступ по SSH
# $host — проверяемое место назначения.
teleport-checking = Проверка { $host } и запущенных программ...
# Первая строка обзора: куда переносится работа и как. $host — место
# назначения, $repository — репозиторий, открытый там, $path — рабочая копия.
teleport-to-origin = На { $host } · { $repository }. Тот же remote origin.
teleport-to-remote = На { $host } · { $repository }. Общий remote.
teleport-to-name = На { $host } · { $repository }. Совпадает только имя; remote отличаются.
teleport-to-reclaim = На { $host } · { $repository }. Возвращает работу в рабочую копию, из которой она ушла.
teleport-to-existing = На { $host } · { $path }. Открывает уже существующую там рабочую копию.
teleport-to-clone = На { $host } · { $path }. Сначала клонирует репозиторий туда.
teleport-to-copy = На { $host } · { $path }. Сначала копирует репозиторий туда.
teleport-state = Ветка { $branch } · { $unpushed ->
    [one] { $unpushed } неотправленный коммит
   *[other] неотправленных коммитов: { $unpushed }
} · { $changed ->
    [one] { $changed } изменённый файл
   *[other] изменённых файлов: { $changed }
}, неотслеживаемых: { $untracked }
teleport-github-token = { $host } не может сам обратиться к GitHub, поэтому ваш токен GitHub CLI устанавливается там для этого репозитория — для git pull и push.
teleport-github-unavailable = { $host } не может обратиться к GitHub, а GitHub CLI здесь не вошёл в аккаунт, поэтому pull и push там работать не будут.
teleport-name-only = Совпадение только по имени: remote этого репозитория там отличаются.
# Вкладка переноса, нумерация с 1, с меткой, которую дал пользователь.
teleport-tab = Вкладка { $number }
teleport-tab-labeled = Вкладка { $number }: { $label }
# Вкладка, которая будет работать в Herdr 2 на месте назначения; $tab — её заголовок выше.
teleport-tab-herdr-2 = { $tab } · Herdr 2
# $tab — заголовок вкладки; вкладка будет работать в tmux на месте назначения.
teleport-tab-tmux = { $tab } · tmux
teleport-too-many-tabs = Открыто слишком много вкладок, чтобы добавить { $count ->
    [one] { $count } вкладку Herdr 2
    [few] { $count } вкладки Herdr 2
   *[other] { $count } вкладок Herdr 2
}, которые открывает этот перенос. Сначала закройте часть из них.
# Что запускает панель на месте назначения. $program — имя программы,
# $agent — агент, который продолжит работу, $command — командная строка.
teleport-pane-shell = Оболочка
teleport-pane-resume = { $agent }: возобновить сессию
teleport-pane-resume-chat = Чат { $agent }: продолжить с историей
teleport-pane-new-chat = Чат { $agent }: начать новый, история останется здесь
teleport-pane-chat-arguments = { $chat } ({ $arguments })
teleport-pane-chat-tools = { $chat }, без дополнительных инструментов: { $tools }
teleport-pane-handoff-again = { $program }: заметка передачи, затем запуск заново
teleport-pane-handoff-to = { $program }: заметка передачи, продолжит { $agent }
teleport-pane-start = Запустить { $command }
teleport-pane-run = Выполнить { $command }
teleport-pane-missing = { $program }: не установлен там, пропускается
teleport-left-behind = Невыбранные игнорируемые файлы остаются здесь. Как только место назначения будет готово, программы здесь остановятся, а рабочая копия останется.
teleport-moving-to = Перенос на { $host }...
# Шаги переноса, как их называет строка прогресса.
teleport-step-starting = Запуск
teleport-step-discover = поиск подходящих репозиториев
teleport-step-review = проверка переноса
teleport-step-clone = копирование репозитория в место назначения
teleport-step-open = открытие репозитория в месте назначения
teleport-step-handoff = запрос заметок передачи у агентов
teleport-step-capture = сбор коммитов и изменений
teleport-step-transfer = копирование изменений в место назначения
teleport-step-fetch = получение ветки в месте назначения
teleport-step-create-worktree = создание рабочего дерева в месте назначения
teleport-step-restore = восстановление незакоммиченных изменений
teleport-step-tabs = пересоздание вкладок
teleport-step-retire = остановка программ в исходном рабочем пространстве
teleport-step-credentials = установка учётных данных GitHub в месте назначения
teleport-step-sessions = перенос сессий агентов
teleport-step-launch = запуск программ
teleport-keeps-moving = Закрытие этого диалога не остановит перенос.
teleport-source-closes-later = Исходное рабочее пространство закроется только когда место назначения будет готово.
teleport-review = Проверить
teleport-moving = Перенос...
teleport-close = Закрыть
teleport-hide = Скрыть
teleport-cancel = Отмена
# Что не перенеслось при переносе, который в остальном завершился; показывается
# после него как $first. $agent и $program — имена программ, $pane — ID панели,
# $host — место назначения, а $error — причина.
teleport-warning-started-afresh = { $agent } запущен заново: { $error }
teleport-warning-envrc = Репозиторий отслеживает .envrc, поэтому GH_TOKEN не был добавлен; git pull и push всё равно работают
teleport-warning-github = Доступ к GitHub не был настроен: { $error }
teleport-warning-no-note-from = Нет заметки передачи от { $pane }: { $error }
teleport-warning-no-note = Нет заметки передачи: { $error }
teleport-warning-missing = { $program } не установлен на { $host }
teleport-warning-pane-open = Исходная панель осталась открытой: { $error }
# Всплывающие сообщения, когда перенос завершается при закрытом диалоге.
teleport-failed = Телепорт не удался: { $error }
teleport-done = Телепортировано на { $host }
# $first — первое предупреждение, от самого переноса.
teleport-done-warnings = { $count ->
    [one] Телепортировано на { $host } с одним предупреждением: { $first }
   [few] Телепортировано на { $host }, предупреждения ({ $count }): { $first }
   *[other] Телепортировано на { $host }, предупреждений: { $count }: { $first }
}

teleport-add-project = Добавить проект и телепортировать
teleport-files-choose = Выбрать игнорируемые файлы для копирования…
teleport-files-retry = Повторить поиск игнорируемых файлов
teleport-files-scanning = Поиск игнорируемых файлов…
teleport-files-failed = Не удалось перечислить игнорируемые файлы. На обоих хостах нужен Python 3. Телепортацию можно выполнить и без этих файлов. { $error }
teleport-files-empty = Нет подходящих игнорируемых файлов. Целые игнорируемые папки и файлы больше 1 МиБ пропускаются.
teleport-files-summary = Копировать игнорируемые файлы · выбрано { $count } из { $total } · { $bytes } Б
teleport-files-hint = Выбирайте только секреты, которым доверяете этот хост. Существующие файлы никогда не заменяются. Игнорируемые папки и файлы больше 1 МиБ пропускаются.
teleport-files-bytes = { $bytes } Б
teleport-files-truncated = Показаны первые 64 подходящих файла.
teleport-files-limit = Выберите меньше файлов, чтобы уложиться в 8 МиБ.
teleport-choose-project = Подходят несколько проектов. Выберите, где создать рабочее дерево.
teleport-change-host = Сменить хост

# Why a worktree an agent asked to move by itself stays where it is. $host is
# a device's name.
teleport-stay-off = Автоматические перемещения выключены. Пользователь может разрешить их в «Настройки > Общие > Автоматические перемещения».
teleport-stay-history = Историю автоматических перемещений не удаётся прочитать или сохранить, поэтому ничего не перемещается. Чтобы начать новую, пользователь может закрыть Sheprd и удалить automatic-moves.json из его папки состояния.
teleport-stay-cooldown = Этот worktree недавно переместился автоматически. Снова он сможет переместиться через { $minutes ->
    [one] { $minutes } минуту
    [few] { $minutes } минуты
   *[other] { $minutes } минут
}.
teleport-stay-daily-limit = За последние 24 часа этот worktree уже переместился автоматически { $moves ->
    [one] { $moves } раз
    [few] { $moves } раза
   *[other] { $moves } раз
}.
teleport-stay-source-unknown = Нагрузка этого устройства пока неизвестна.
teleport-stay-source-not-busy = Это устройство не загружено, поэтому worktree остаётся здесь.
teleport-stay-no-allowed-host = Ни одно другое устройство, разрешённое для автоматических перемещений, сейчас не может принять этот worktree.
teleport-stay-target-unknown = Нагрузка разрешённых устройств пока неизвестна.
teleport-stay-no-clear-gain = Ни на одном разрешённом устройстве нет заметно большего запаса ресурсов, чем на этом.
teleport-stay-would-return = На { $host } есть запас ресурсов, но за последние 24 часа этот worktree уже автоматически перемещался туда или оттуда.
teleport-stay-host-taken = На { $host } есть запас ресурсов, но туда только что переместились другие worktree. Повторите попытку через несколько минут.
