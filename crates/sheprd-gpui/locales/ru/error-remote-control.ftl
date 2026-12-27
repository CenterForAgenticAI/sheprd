# Ошибки удалённого управления, показываемые в Настройки > Удалённый доступ и
# диалоге сопряжения. remote.port, remote.certificate и remote.device_idle_days
# — ключи конфигурации; sheprd-remote-control — имя программы.

# $key — ключ сертификата в конфигурации: cert или key.
error-remote-control-certificate-path = remote.certificate { $key } должен быть абсолютным UTF-8 путём
# $pane — идентификатор панели, которую отметили как избранную.
error-remote-control-favorite-pane = { $pane } — это не панель, которую этот компьютер может добавить в избранное
# $host — элемент remote.github_hosts в том виде, как его ввёл пользователь.
error-remote-control-github-host = remote.github_hosts содержит { $host }, но это не имя хоста
error-remote-control-idle-days = remote.device_idle_days должен быть от 0 (никогда) до 365
# $operation — операция, которая не удалась для файла или папки $path.
error-remote-control-io = { $operation ->
    [create] Не удалось создать { $path }
    [write] Не удалось записать { $path }
   *[remove] Не удалось удалить { $path }
}
error-remote-control-no-state-dir = У Sheprd нет каталога состояния для удалённого управления
error-remote-control-pairing-address = Выбранный адрес сопряжения не обслуживается этим компьютером
error-remote-control-pairing-url = Демон вернул некорректный URL сопряжения
# $path — файл, который будет указан в определении службы.
error-remote-control-path-text = { $path } нельзя использовать в определении службы
error-remote-control-port = remote.port должен быть от 1 до 65535
error-remote-control-program-missing = sheprd-remote-control не найден рядом с Sheprd и в PATH
# $relay — элемент remote.relays в том виде, как его ввёл пользователь.
error-remote-control-relay = remote.relays содержит { $relay }, но это не адрес реле
# $relay — элемент remote.relays; $reason — одно из сообщений
# error-remote-control-relay-label-* ниже.
# $max — количество реле.
error-remote-control-relay-tokens = Sheprd хранит токены прослушивания не более чем для { $max } реле
error-remote-control-relay-label = remote.relays задаёт для { $relay } метку, которую нельзя использовать: { $reason }
# $field — ключ метки в конфигурации: name, description или tag.
error-remote-control-relay-label-blank = поле { $field } пустое
error-remote-control-relay-label-control = поле { $field } содержит управляющий символ, например перенос строки
# $max — количество символов.
error-remote-control-relay-label-length = поле { $field } длиннее { $max } символов
error-remote-control-relay-label-tags = у него больше { $max } тегов
error-remote-control-qr = Ссылка для сопряжения не помещается в QR-код
# $program — команда менеджера служб, например launchctl или systemctl;
# $status — как она завершилась; $stderr — её вывод.
error-remote-control-service = { $program } завершился с ошибкой ({ $status }): { $stderr }
# $program — имя команды, например launchctl.
error-remote-control-spawn = Не удалось запустить { $program }
error-remote-control-unexpected = Демон удалённого управления вернул ответ неверного типа
error-remote-control-unknown-user = Windows не смог определить текущего пользователя
error-remote-control-unsupported = Удалённое управление нельзя запустить как службу на этой платформе
error-remote-control-connect = не удалось подключиться к демону удалённого управления
# $message — текст ошибки от демона.
error-remote-control-daemon = демон удалённого управления отказал: { $message }
error-remote-control-no-answer = демон удалённого управления закрыл соединение, не ответив

# Регистрация демона удалённого управления хоста для телефона,
# сопряжённого в другом месте.
# $path — файл конфигурации демона на хосте.
error-remote-control-enroll-config = { $path } содержит некорректный TOML
error-remote-control-enroll-no-home = у этого хоста нет домашнего каталога
error-remote-control-enroll-not-started = демон удалённого управления на этом хосте не запустился
error-remote-control-enroll-outdated = демон удалённого управления на этом хосте старше, чем Sheprd; обновите его
error-remote-control-enroll-settings-locked = Sheprd на этом хосте удерживал { $path } заблокированным
error-remote-control-enroll-unexpected = демон удалённого управления вернул ответ неверного типа
