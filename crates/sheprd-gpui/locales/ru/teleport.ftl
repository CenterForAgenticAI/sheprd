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
teleport-too-many-tabs = На всех хостах открыто слишком много вкладок, чтобы добавить { $count ->
    [one] { $count } вкладку Herdr 2
    [few] { $count } вкладки Herdr 2
   *[other] { $count } вкладок Herdr 2
}, которые открывает этот перенос. Сначала закройте часть из них.
teleport-too-many-tabs-host = На { $host } открыто слишком много вкладок, чтобы добавить { $count ->
    [one] { $count } вкладку Herdr 2
    [few] { $count } вкладки Herdr 2
   *[other] { $count } вкладок Herdr 2
}, которые открывает там этот перенос. Сначала закройте там часть из них.
# Что запускает панель на месте назначения. $program — имя программы,
# $agent — агент, который продолжит работу, $command — командная строка.
teleport-pane-shell = Оболочка
teleport-pane-resume = { $program }: возобновить сессию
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
teleport-warning-started-afresh = { $program } запущен заново: { $error }
teleport-warning-envrc = Репозиторий отслеживает .envrc, поэтому GH_TOKEN не был добавлен; git pull и push всё равно работают
teleport-warning-github = Доступ к GitHub не был настроен: { $error }
teleport-warning-ignored-files = Игнорируемые файлы не скопированы: { $error }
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
teleport-stay-off = Автоматические перемещения выключены. Пользователь может включить их в «Настройки > Общие > Автоматические перемещения».
teleport-stay-not-answered = На { $host } явно больше места, но пользователь ещё не ответил, можно ли рабочим деревьям перемещаться туда автоматически. Вопрос остаётся на экране, и ответ подействует на следующие перемещения.
teleport-stay-history = Историю автоматических перемещений не удаётся прочитать или сохранить, поэтому ничего не перемещается. Пользователь может проверить, доступна ли для записи папка состояния Sheprd. Если файл automatic-moves.json в ней повреждён, можно закрыть Sheprd и удалить его: начнётся новая история, но сбросятся и ограничения за последние 24 часа.
teleport-stay-unnamed = Sheprd не может отличить перемещения этого рабочего дерева от других: у репозитория, ветки или устройства нет имени или оно слишком длинное. Соблюсти ограничения нельзя, поэтому оно не перемещается автоматически.
teleport-stay-cooldown = Автоматическое перемещение этого worktree недавно началось, даже если не завершилось. Следующее может начаться через { $minutes ->
    [one] { $minutes } минуту
    [few] { $minutes } минуты
   *[other] { $minutes } минут
}.
teleport-stay-daily-limit = За последние 24 часа автоматическое перемещение этого worktree, включая незавершённые, уже начиналось { $moves ->
    [one] { $moves } раз
    [few] { $moves } раза
   *[other] { $moves } раз
}.
teleport-stay-source-unknown = Нагрузка этого устройства пока неизвестна.
teleport-stay-source-not-busy = Это устройство не загружено, поэтому worktree остаётся здесь.
teleport-stay-no-allowed-host = Ни одно другое устройство, доступное для автоматических перемещений, сейчас не может принять этот worktree.
teleport-stay-target-unknown = Нагрузка разрешённых устройств пока неизвестна.
teleport-stay-no-clear-gain = Ни на одном разрешённом устройстве нет заметно большего запаса ресурсов, чем на этом.
teleport-stay-would-return = На { $host } есть запас ресурсов, но за последние 24 часа уже начиналось автоматическое перемещение этого worktree туда или оттуда, даже если оно не завершилось.
teleport-stay-host-taken = На { $host } есть запас ресурсов, но туда только что начали перемещаться другие worktree. Повторите попытку через несколько минут.

teleport-auto-queued = { $worktree } переместится автоматически
teleport-auto-queued-detail = Ожидание, пока агенты закончат. Если закрыть Sheprd, перемещение отменится.
teleport-auto-checking = Проверка, на каком устройстве есть место…
# Вопрос задаётся один раз для каждого устройства; кнопки: «Отмена», «Не разрешать», «Разрешить».
teleport-auto-ask = Разрешить { $worktree } автоматически переместиться на { $host }?
teleport-auto-ask-detail = Агент попросил о перемещении, а на { $host } явно больше места. Если разрешить, Sheprd больше не спросит о { $host }: любой агент сможет переместить туда своё рабочее дерево. Небольшие игнорируемые файлы, например .env, копируются тоже, включая пароли и ключи.
# Над пояснением, когда перемещение больше не ждёт ответа.
teleport-auto-ask-late = Пока рабочее дерево осталось на месте. Ответ подействует на следующее перемещение.
teleport-auto-allow = Разрешить
teleport-auto-refuse = Не разрешать
# Это агент читает о своём ожидающем перемещении.
teleport-auto-asking = Ожидание ответа пользователя, можно ли рабочим деревьям автоматически перемещаться на { $host }.
teleport-auto-moving = Перемещение { $worktree } на { $host }
teleport-auto-stopping = Остановка перемещения…
teleport-auto-moved = { $worktree } теперь работает на { $host }
teleport-auto-moved-detail = Кеш сборки и игнорируемые файлы остались на { $host }.
# $count — сколько небольших игнорируемых файлов, например .env, скопировано;
# $host — устройство, которое рабочее дерево покинуло.
teleport-auto-moved-files = Скопировано и { $count ->
    [one] { $count } небольшой игнорируемый файл
    [few] { $count } небольших игнорируемых файла
   *[other] { $count } небольших игнорируемых файлов
}. Кеш сборки и остальные игнорируемые файлы остались на { $host }.
teleport-auto-untold = Не удалось сообщить чату о перемещении. Откройте его и попросите агента продолжить.
teleport-auto-went-on = Во время перемещения работа в чате на { $host } продолжилась, поэтому открыты обе копии. Агента на новом устройстве не просили продолжать.
teleport-auto-unsure = Sheprd не удалось проверить, продолжилась ли работа в чате на { $host }, поэтому могут быть открыты обе копии. Агента на новом устройстве не просили продолжать. Проверьте обе и продолжите в одной из них.
teleport-auto-stayed = { $worktree } не перемещён
teleport-auto-dismiss = Скрыть
teleport-auto-show = Показать
teleport-auto-busy = Идёт автоматическое перемещение. Повторите, когда оно закончится.
teleport-auto-not-allowed = Автоматическое перемещение на { $host } не разрешено. Его можно разрешить в разделе «Настройки > Общие > Автоматические перемещения».
teleport-auto-working = Агент в этом рабочем дереве ещё работает. Добавьте --when-idle, чтобы переместить его, когда все агенты освободятся.
teleport-auto-expired = Рабочее дерево не освободилось за 30 минут, поэтому перемещение отменено.
teleport-auto-chat-gone = Чат, который попросил о перемещении, там больше не открыт.
teleport-auto-cancelled = Перемещение отменено.
teleport-auto-abandoned = Команда, которая попросила о перемещении, перестала ждать ответа, поэтому рабочее дерево остаётся на месте.
teleport-auto-quit = Sheprd закрылся до завершения перемещения, поэтому рабочее дерево остаётся на месте.
teleport-auto-failed = Перемещение не удалось.
teleport-auto-failed-step = Перемещение не удалось на этом шаге: { $step }
teleport-auto-copy-left = { $error } На { $host } могло остаться новое рабочее дерево, которое никто не использует.
teleport-auto-would-move = На { $host } явно больше места, рабочее дерево переместилось бы туда.
teleport-auto-would-move-idle = На { $host } явно больше места, рабочее дерево переместилось бы туда, когда агенты освободятся.
teleport-auto-would-ask = На { $host } явно больше места, рабочее дерево переместилось бы туда с разрешения пользователя. Sheprd спросит его, когда поступит запрос на перемещение.
