# Виртуальные машины Railway как облачные устройства, доступ по SSH-ключу,
# который создаёт это приложение или выбирает пользователь. $path — файл
# закрытого SSH-ключа. $detail — текст от Railway, сохраняется как есть.

error-remote-railway-keygen-missing = Для устройств Railway нужен ssh-keygen в PATH; его не удалось запустить.
# $status — код завершения ssh-keygen, как сообщает программа: Some(1) или
# None, если процесс остановлен сигналом.
error-remote-railway-keygen = ssh-keygen не смог создать или прочитать ключ (код выхода { $status }).
error-remote-railway-keygen-timeout = ssh-keygen не завершился в течение 30 секунд.
error-remote-railway-unusable-key = { $path } — непригодный закрытый SSH-ключ. Для ключа, защищённого парольной фразой, рядом должен лежать файл .pub, и ключ должен быть загружен в ваш SSH-агент.
error-remote-railway-key-name = Используйте от 1 до 64 букв, цифр, точек, подчёркиваний или дефисов; имя не должно начинаться с точки или дефиса и не должно заканчиваться на .pub.
error-remote-railway-key-exists = { $path } уже существует, а Sheprd никогда не заменяет ключ. Выберите другое имя.
error-remote-railway-key-path = Выберите абсолютный путь к закрытому SSH-ключу.
error-remote-railway-key-file = Не удалось использовать файл ключа { $path }.
# $path — файл, в котором хранятся сохранённые устройства Railway.
error-remote-railway-store = Не удалось обновить { $path }.
error-remote-railway-no-identity = У этого устройства нет сохранённого пути к ключу. Удалите его и настройте заново.
error-remote-railway-key-missing = SSH-ключ для этого устройства отсутствует: { $path }. Он никогда не заменяется новым; восстановите его или удалите устройство.
error-remote-railway-key-changed = Ключ в { $path } не тот, с которым было настроено это устройство, поэтому он не был использован. Восстановите этот ключ или удалите устройство и настройте его заново.
error-remote-railway-public-key-mismatch = Открытый ключ рядом с { $path } не соответствует закрытому ключу. Восстановите подходящий файл .pub перед подключением.
error-remote-railway-terminal = Не удалось открыть терминал для создания виртуальной машины Railway.
error-remote-railway-terminal-unsupported = Для создания виртуальной машины нужен терминал, который эта сборка Sheprd не может открыть.
error-remote-railway-create-timeout = Railway не завершил создание виртуальной машины в течение 90 секунд.
error-remote-railway-create-refused = Railway не создал виртуальную машину для этого ключа: { $detail }
# railway.new — веб-адрес Railway.
error-remote-railway-unreachable = Не удалось связаться с railway.new: { $detail }
