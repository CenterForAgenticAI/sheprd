# Сбои подключения к демону Herdr («серверу Herdr») на этом компьютере,
# по SSH или в WSL, и обмен с ним после подключения. Большинство показываются
# в уведомлении о соединении или внутри $error другого сообщения. «Конечная
# точка» — протокол соединения демона; «поверхность» — содержимое экрана
# панели; «запуск» — один прогон демона. $error — сбой, как его описывает
# система или разбор; $status — как завершился процесс, словами системы.
# Команда `herdr update` остаётся как есть.

# $version — версия Herdr на хосте, как её сообщает хост. $fix — кто должен
# обновиться: app (это приложение) или daemon (Herdr на хосте).
error-client-bridge-incompatible = { $fix ->
    [app] Herdr на этом хосте не может обслужить это приложение; обновите Sheprd
   *[daemon] Herdr на этом хосте не может обслужить это приложение; выполните `herdr update` и переподключитесь
}
error-client-bridge-incompatible-version = { $fix ->
    [app] Herdr (версия { $version }) на этом хосте не может обслужить это приложение; обновите Sheprd
   *[daemon] Herdr (версия { $version }) на этом хосте не может обслужить это приложение; выполните `herdr update` и переподключитесь
}
error-client-cancelled = клиент остановлен
error-client-catalog-limit = каталог конечных точек превышает предел хранения
error-client-catalog-not-file = каталог конечных точек не обычный файл
error-client-catalog-schema = неверная схема каталога конечных точек
error-client-catalog-version-or-count = неподдерживаемая версия каталога или слишком много профилей
# $version — самая старая версия Herdr, с которой работает это приложение.
error-client-closed-before-welcome = сервер Herdr закрыл соединение без ответа; вероятно, он старее { $version }, которую требует это приложение. Выполните `herdr update` и переподключитесь
error-client-command-boot = команда не соответствует готовому снимку запуска
error-client-disconnected = клиент отключён
error-client-empty-surface = размеры поверхности должны быть ненулевыми
error-client-encoded-surface-before-baseline = закодированная поверхность до базовой
# $server_version — версия демона; $generation и $ours — поколения протокола,
# которые понимают демон и это приложение. $fix — кто должен обновиться:
# app (это приложение) или daemon (Herdr).
error-client-endpoint-generation = { $fix ->
    [app] сервер Herdr { $server_version } говорит поколением конечных точек { $generation }, это приложение — { $ours }; обновите Sheprd
   *[daemon] сервер Herdr { $server_version } говорит поколением конечных точек { $generation }, это приложение — { $ours }; выполните `herdr update` и переподключитесь
}
error-client-event-receiver-dropped = приёмник событий отброшен
error-client-expected-welcome = ожидалось приветствие стабильной конечной точки
error-client-forward-control = не удалось создать приватную папку управления пробросом порта
error-client-forward-exit = проброс порта SSH завершился ({ $status }); проверьте доверие к хосту, аутентификацию и сеть
error-client-forward-local-port = нет свободного локального порта для проброса
error-client-forward-refused = SSH не смог слушать на локальном порту ({ $status })
error-client-forward-spawn = не удалось запустить SSH для проброса порта
error-client-forward-timeout = SSH не подключился вовремя; проверьте доверие к хосту и аутентификацию
error-client-frame-length = недопустимая длина кадра
error-client-frame-prefix = недопустимый префикс кадра
error-client-full = очередь команд клиента заполнена
error-client-geometry-limit = геометрия поверхности превышает пределы конечной точки
error-client-handshake-timeout = рукопожатие/снимок истекли по времени
error-client-health-timeout = проверка работоспособности конечной точки истекла по времени
error-client-incompatible-codecs = несовместимые поколения конечной точки/кодеков
error-client-input-write-timeout = запись терминального ввода истекла по времени; требуется переподключение
error-client-invalid-git-dir = папка удалённого репозитория должна быть абсолютным путём
error-client-invalid-session = недопустимое имя сессии
error-client-io = сбой ввода-вывода клиента: { $error }
error-client-json = недопустимый JSON конечной точки: { $error }
error-client-legacy-daemon = этот сервер Herdr старее протокола конечных точек; выполните `herdr update` и переподключитесь
error-client-missing-boot-id = недопустимая команда клиента: требуется идентификатор запуска снимка
# $server_version — версия Herdr на SSH-хосте.
error-client-missing-health-check = сервер Herdr { $server_version } на этом SSH-хосте не имеет возможности health_check; выполните `herdr update` там и переподключитесь
# $server_version — версия демона.
error-client-missing-surface-interest = сервер Herdr { $server_version } не поддерживает безопасный интерес к поверхности; выполните `herdr update` и переподключитесь
error-client-no-local-socket = у удалённых конечных точек нет локального пути сокета
error-client-partial-frame-timeout = частичный кадр истёк по времени
error-client-patch-before-baseline = патч до базовой версии
error-client-profile-id = недопустимый или повторяющийся идентификатор профиля конечной точки
error-client-profile-label = недопустимая метка конечной точки
error-client-remote-command = удалённая команда завершилась неудачей ({ $status })
error-client-remote-output = удалённая команда вернула неожиданный вывод
error-client-request-timeout = запрос конечной точки истёк по времени; не воспроизводится
error-client-response-boot = несоответствие запуска ответа
error-client-response-id = несоответствие идентификатора ответа
error-client-response-limit = превышен предел ответа
error-client-response-missing-result = ответ конечной точки не содержит ни результата, ни ошибки
error-client-response-schema = недопустимый ответ конечной точки
error-client-response-type = конечная точка ответила результатом другого метода
error-client-script-cancelled = сценарий хоста отменён
error-client-script-connect = не удалось связаться с хостом для сценария: { $error }
# $stderr — конец того, что сценарий напечатал на хосте, как он напечатал.
error-client-script-exit = сценарий хоста завершился неудачей ({ $status }): { $stderr }
error-client-script-input = не удалось прочитать ввод сценария хоста
error-client-script-io = сбой ввода-вывода сценария хоста
error-client-script-output = не удалось записать вывод сценария хоста
error-client-script-output-limit = вывод сценария хоста превышает предел
error-client-script-spawn = не удалось запустить сценарий хоста
error-client-script-timeout = сценарий хоста не продвигался до дедлайна
error-client-script-unsupported = сценарии хоста требуют клиента Linux или macOS
error-client-script-worker = рабочий процесс сценария хоста завершился сбоем
error-client-selection-limit = выбор конечной точки превышает предел хранения
error-client-selection-not-file = выбор конечной точки не обычный файл
error-client-selection-schema = неверная схема выбора конечной точки
error-client-selection-unavailable = выбранная конечная точка отсутствует или отключена
error-client-selection-version = неподдерживаемая версия выбора конечной точки
error-client-snapshot-identity = запуск конечной точки изменился или версия снимка регрессировала; требуется переподключение
error-client-socket-closed = сокет закрыт
error-client-storage-destination-not-file = место назначения хранения не обычный файл
error-client-storage-path = недопустимый путь хранения
error-client-surface-before-snapshot = поверхность до снимка
error-client-surface-encoding-not-negotiated = кодировка поверхности не была объявлена конечной точкой
error-client-surface-identity = недопустимая идентичность/версия поверхности
error-client-unsolicited-response = незапрошенный ответ
error-client-unsupported-method = метод не объявлен конечной точкой
error-client-unsupported-surface-interest = возможности интереса к поверхности не объявлены конечной точкой
error-client-upload-cancelled = передача файла по SSH отменена
# $error — причина сбоя загрузки; временные файлы, оставшиеся на хосте,
# также не удалось удалить.
error-client-upload-cleanup = { $error }; очистка удалённых временных файлов тоже не удалась
error-client-upload-cleanup-path = очистка требует неизменённых абсолютных путей, возвращённых upload_files
error-client-upload-exit = передача файла по SSH завершилась неудачей; проверьте доверие к хосту, аутентификацию и удалённое хранилище
error-client-upload-io = сбой ввода-вывода передачи файла по SSH
error-client-upload-name = передача файла требует базового имени UTF-8 без управляющих символов
error-client-upload-not-file = источник передачи файла не обычный файл
error-client-upload-path-limit = передача файла по SSH принимает не более 256 путей
error-client-upload-response = недопустимый или чрезмерный ответ передачи файла по SSH
error-client-upload-size-overflow = общий размер передачи файла превышает u64
error-client-upload-source-changed = источник передачи файла изменил длину
error-client-upload-timeout = передача файла по SSH не продвигалась 30 секунд
error-client-upload-unsupported = передача файла по SSH требует клиента Linux или macOS
error-client-welcome-kind = ожидался endpoint.welcome.v1
# $code и $message — причина отказа демона в соединении, его словами.
error-client-welcome-rejected = { $code }: { $message }
