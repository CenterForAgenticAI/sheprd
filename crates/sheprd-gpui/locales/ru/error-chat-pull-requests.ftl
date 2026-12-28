# `sheprd chat pr`: чтение или добавление запросов на вытягивание чата агентом.

error-chat-pull-requests-closed = Чат закрыл соединение до ответа
error-chat-pull-requests-connect = Чат не запущен или недоступен
# $reason — слова GitHub CLI, по-английски.
error-chat-pull-requests-github = GitHub не ответил: { $reason }
error-chat-pull-requests-github-answer = Не удалось прочитать ответ GitHub
# $variable — имя переменной окружения.
error-chat-pull-requests-invalid-endpoint = { $variable } не называет чат
error-chat-pull-requests-invalid-url = Не адрес запроса на вытягивание GitHub, например https://github.com/OWNER/REPO/pull/7
error-chat-pull-requests-io = Обмен с чатом не удался
# $pane — идентификатор панели.
error-chat-pull-requests-many-pane-chats = В панели { $pane } работает больше одного чата: укажите его по идентификатору конечной точки
error-chat-pull-requests-no-chat = { $variable } не задана: запустите это как агент чата Sheprd
error-chat-pull-requests-no-endpoint-dir = Ни XDG_STATE_HOME, ни HOME не заданы, поэтому чат не найти
# $pane — идентификатор панели.
error-chat-pull-requests-no-pane-chat = В панели { $pane } на этом компьютере не найдено запущенного чата
error-chat-pull-requests-no-pull-request = GitHub не показывает этот запрос на вытягивание данной учётной записи
# --pane и --cwd — флаги командной строки; не переводить.
error-chat-pull-requests-no-rail-target = Не запущено агентом чата Sheprd: назовите чат через --pane ID или рабочее дерево через --cwd PATH
# $path — файл или папка, $reason — ошибка системы.
error-chat-pull-requests-open = Не удалось открыть { $path }: { $reason }
# $reason указывает, какая часть панели неверна, по-английски.
error-chat-pull-requests-panel = Панель неверна: { $reason }
# $reason — ошибка JSON с номером строки и колонкой, по-английски.
error-chat-pull-requests-panel-json = JSON панели неверен: { $reason }
error-chat-pull-requests-protocol = Чат отправил сообщение, которое эта версия не может прочитать
error-chat-pull-requests-refused = Чат отклонил соединение
# $reason — собственная причина чата, уже на языке читателя.
error-chat-pull-requests-rejected = Чат отклонил: { $reason }
error-chat-pull-requests-timeout = Чат не ответил вовремя
