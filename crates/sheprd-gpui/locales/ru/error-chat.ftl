# Чаты агентов: соединение с sheprd-acp, программа чата в панели и
# запуск нового чата. [chat.env] и [chat.mirrors] — таблицы конфига.

error-chat-apply = изменение чата не помещается в стенограмму
error-chat-busy = слишком много команд чата ждут ответа
# $reason — причина выхода программы чата, как её называет протокол.
error-chat-bye = программа чата завершилась: { $reason }
error-chat-closed = программа чата закрыла соединение
error-chat-connect = не удалось связаться с программой чата
# $name — имя переменной, как его пишет конфиг.
error-chat-environment-name = `{ $name }` не может быть переменной окружения чата
# $count — больше всего переменных, $bytes — больше всего байт.
error-chat-environment-size = [chat.env] содержит больше { $count } переменных или { $bytes } байт
error-chat-handshake = программа чата не поздоровалась первой
error-chat-mirror-config = [chat.mirrors] принимает не более 16 корректных идентификаторов панели и конечной точки
error-chat-no-endpoint-dir = нет приватной папки для сокетов чатов
error-chat-no-shared-login = ожидание общего соединения с хостом
error-chat-not-attached = представление чата не подключено
error-chat-overflow = представление чата отстало от программы
error-chat-read = не удалось прочитать из программы чата
error-chat-read-only = Это стенограмма только для чтения; отвечайте в терминале агента
error-chat-remote = не удалось связаться с программой чата на её хосте
error-chat-spawn = не удалось запустить рабочий процесс чата
# $got и $after — позиции в потоке изменений программы чата.
error-chat-stream = изменение чата { $got } не следует за { $after }
# $version — номер версии протокола.
error-chat-version = программа чата говорит протоколом версии { $version }

# $agent — имя агента, например Claude Code.
error-chat-start-agent-missing = { $agent } не установлен на этом хосте
error-chat-start-brief-host = краткое описание не на хосте чата
error-chat-start-find-unsupported = sheprd-acp на этом компьютере не умеет искать; обновите Sheprd
error-chat-start-brief-unsupported = sheprd-acp на этом компьютере старее кратких описаний; обновите Sheprd, чтобы запустить чат с ним
error-chat-start-resume-remote = сессию можно возобновить только на этом компьютере
error-chat-start-resume-starting = чат для этой сессии ещё запускается
error-chat-start-disabled = Чаты ACP отключены в настройках
error-chat-start-line = команда чата не может быть введена в оболочку
error-chat-start-no-workspace = ни одно рабочее пространство не сфокусировано
error-chat-start-pane-closed = чат, из которого он был выбран, закрыт
error-chat-start-not-connected = Sheprd не подключён
error-chat-start-not-local = у этой панели нет поддерживаемого маршрута чата
error-chat-start-program-missing = sheprd-acp не найден рядом с Sheprd или в PATH
error-chat-start-program-unknown = Sheprd всё ещё ищет sheprd-acp
error-chat-start-response = Ответ Herdr не назвал вкладку чата
error-chat-start-slot-busy = Выполняется другая операция со вкладкой. Этот чат не запустился; дождитесь её завершения и повторите.
error-chat-start-timeout = Herdr не открыл вкладку чата вовремя

# Перемещение терминального агента в чат. $agent — имя агента, например
# Claude Code; $name — как Herdr называет агента панели; $folder — путь папки.
error-chat-convert-already-chat = панель уже выполняет чат
error-chat-convert-already-converting = другой агент ещё перемещается в чат
error-chat-convert-answer = не удалось прочитать процессы панели
error-chat-convert-claimed = другое окно перемещает этого агента в чат
error-chat-convert-busy = { $agent } занят; дождитесь простоя
error-chat-convert-folder-gone = папка сессии { $folder } исчезла, например из-за удаления рабочего дерева
error-chat-convert-host-program = sheprd-acp не найден на этом хосте
error-chat-convert-line = папку или флаги сессии нельзя безопасно ввести
error-chat-convert-moved = панель изменилась до остановки агента
error-chat-convert-no-agent = панель не выполняет агента
error-chat-convert-no-core-session = Нет проверенной сессии для { $agent }; установите интеграцию сессии Sheprd и перезапустите агента
error-chat-convert-no-core-session-agy = Sheprd не удалось подтвердить этот сеанс Antigravity. Выполните `sheprd-acp session-install agy`, перезапустите агент командой `agy --no-server` и дождитесь завершения одного хода.
error-chat-convert-no-home = нет домашней папки для поиска сессии агента
error-chat-convert-core = herdr-core: { $error }
error-chat-convert-tmux = tmux: { $error }
# $command — имя агента, как его принимает команда `herdr`, например claude.
error-chat-convert-no-session = Herdr не сообщает сессии для { $agent } в этой панели; выполните `herdr integration install { $command }`, затем перезапустите агента
error-chat-convert-no-shell = { $agent } — собственная программа терминала, без оболочки для запуска чата
error-chat-convert-not-reachable = у этой панели нет поддерживаемого маршрута преобразования в чат
error-chat-convert-not-running = { $agent } не является программой, запущенной в этой панели
error-chat-convert-stale = окно перешло к другому соединению до запуска чата
error-chat-convert-still-running = { $agent } не остановился вовремя; он всё ещё в терминале
error-chat-convert-stopped = рабочий процесс остановился до перемещения агента
error-chat-convert-unknown = { $name } не агент, с которым Sheprd умеет общаться
error-chat-convert-unsupported = { $agent } пока не может перейти в чат
error-chat-convert-worker = не удалось запустить рабочий процесс

# Картинка или длинный текст, вставленные в композер чата и сохранённые в файл.
error-chat-pasted-folder = нет приватной папки для вставленных файлов
error-chat-pasted-write = не удалось сохранить вставленный файл

# Веб-страница, написанная агентом, скопированная в приватный файл для показа в чате.
error-chat-page-folder = нет папки для страниц
error-chat-page-not-file = не путь к файлу
error-chat-page-too-large = страница слишком велика

# Картинка, диаграмма или формула в сообщении чата, которые не удалось нарисовать.
error-chat-visual-base64 = изображение не является корректным base64
error-chat-visual-decode = изображение не удалось декодировать
error-chat-visual-fetch = картинку не удалось получить
# $reason — собственная причина средства отрисовки формулы, по-английски.
error-chat-visual-math = формулу не удалось нарисовать: { $reason }
error-chat-visual-math-limit = формула превышает пределы отрисовки
error-chat-visual-math-parse = формулу не удалось разобрать
error-chat-visual-media-mismatch = картинка не совпала с ожидаемым дайджестом
error-chat-visual-media-unavailable = картинка больше недоступна
error-chat-visual-not-an-image = адрес не отвечает картинкой
error-chat-visual-panicked = средство отрисовки формулы завершилось сбоем

# Почему программа чата ничего не сделала с отправленной окном командой.
error-chat-rejection-empty-prompt = подсказка пуста
error-chat-rejection-prompt-too-long = подсказка длиннее, чем принимает программа
error-chat-rejection-not-ready = агент не может принимать подсказки
error-chat-rejection-not-working = ни один ход не выполняется
error-chat-rejection-unknown-permission = этот запрос разрешения уже был отвечен
error-chat-rejection-unknown-activity = эта работа уже завершилась или не может быть остановлена
error-chat-rejection-unknown-option = это не один из вариантов запроса
error-chat-rejection-invalid-answer = ответ пуст, слишком длинный или содержит больше вариантов, чем принимает вопрос
error-chat-rejection-unknown-mode = у агента нет такого режима
error-chat-rejection-unknown-setting = у агента нет такой настройки или она не принимает это значение
error-chat-rejection-unknown-queued = эта подсказка больше не в очереди
error-chat-rejection-agent-unavailable = программа не смогла доставить команду агенту
error-chat-rejection-agent-fixed = агент чата не может измениться во время работы
error-chat-rejection-agent-missing = этот агент не установлен там, где выполняется чат
error-chat-rejection-once-unavailable = в этом чате другой агент или модель не может ответить на один запрос
error-chat-rejection-invalid-pull-request = это не адрес запроса на вытягивание GitHub, например https://github.com/OWNER/REPO/pull/7
error-chat-rejection-too-many-pull-requests = в чате уже указано { $count } запросов на вытягивание
error-chat-rejection-invalid-rail-panel = панель правой боковой панели неверна или превышает пределы размера и компонентов
error-chat-rejection-too-many-rail-panels = в чате уже сохранено { $count } панелей правой боковой панели
# $count — больше всего файлов, которые принимает одна подсказка.
error-chat-rejection-too-many-attachments = одна подсказка принимает не более { $count } файлов
error-chat-rejection-queue-full = слишком много подсказок ждут; дождитесь конца хода
error-chat-rejection-unknown-file = прикреплённый файл не существует или не может быть прочитан
error-chat-rejection-unsupported = эта программа чата старее Sheprd; запустите новый чат, чтобы использовать это
error-chat-rejection-denied = человек отклонил подсказку гостя
error-chat-rejection-guest-only = соединение, передающее подсказки гостя, может отправлять только подсказки гостя
error-chat-rejection-invalid-guest = имя или инструмент гостя пусты, слишком длинны или содержат управляющие символы или кавычки
error-chat-rejection-hidden-text = подсказка гостя содержит управляющие, невидимые или меняющие направление символы
error-chat-rejection-not-creator = писать этому чату может только чат, который его запустил
error-chat-rejection-stopped-by-person = человек остановил этот чат; он не принимает сообщений, пока человек сам туда не напишет
error-chat-rejection-time-limit = лимит времени чата действует, пока вы не измените его или не напишете в чат
error-chat-rejection-invalid-command = команда пуста, слишком длинная или содержит скрытые символы
error-chat-rejection-too-many-commands = выполняется слишком много команд; дождитесь завершения одной из них
error-chat-rejection-other = программа отклонила команду

# Интерактивная карточка в ответе агента, чей JSON проверяет окно.
error-chat-card-action-gone = неверная интерактивная карточка: действие больше не присутствует
error-chat-card-component = неверная интерактивная карточка: поля или границы компонента
error-chat-card-component-count = неверная интерактивная карточка: количество компонентов
error-chat-card-field-id = неверная интерактивная карточка: идентификаторы полей должны быть уникальными ASCII-именами
error-chat-card-form-value = неверная интерактивная карточка: значение формы
error-chat-card-json = неверный JSON интерактивной карточки
error-chat-card-title = неверная интерактивная карточка: заголовок
error-chat-card-too-large = интерактивная карточка превышает предел размера
error-chat-card-too-many-fields = неверная интерактивная карточка: слишком много редактируемых полей

error-chat-visual-thumbnail = Предпросмотр файла недоступен.

error-chat-rejection-watch-busy = чат занят, поэтому обновление отслеживания не отправлено
