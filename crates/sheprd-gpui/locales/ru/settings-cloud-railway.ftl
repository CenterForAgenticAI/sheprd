# Настройки > Облачные устройства > Railway: без аккаунта, только SSH-ключ,
# с которым создаются новые VM. Пути, имена ключей и машин остаются как есть.

settings-cloud-railway-note = Временная VM из railway.new, созданная с указанным ниже SSH-ключом.
settings-cloud-railway-unavailable = Облачные устройства недоступны в Windows.
settings-cloud-railway-key = SSH-ключ
settings-cloud-railway-source-generate = Сгенерировать новый ключ
settings-cloud-railway-source-existing = Использовать существующий ключ
settings-cloud-railway-key-name = Имя ключа
# Допустимое имя ключа; .pub — расширение файла открытого ключа.
settings-cloud-railway-name-rule = Используйте от 1 до 64 букв, цифр, точек, подчёркиваний или дефисов; имя не должно начинаться с точки или дефиса и не должно заканчиваться на .pub.
# Куда попадает сгенерированный ключ: $folder — папка, $name — имя файла ключа.
settings-cloud-railway-key-location = Будут созданы { $folder }/{ $name } и { $name }.pub.
settings-cloud-railway-key-location-no-ssh = Папка ~/.ssh не найдена, поэтому будут созданы { $folder }/{ $name } и { $name }.pub.
settings-cloud-railway-key-location-checking = Проверка расположения ключа…
settings-cloud-railway-generate = Сгенерировать ключ
settings-cloud-railway-key-created = Создано: { $path }.
settings-cloud-railway-key-path = Путь к приватному ключу
settings-cloud-railway-key-path-note = Файл никогда не изменяется и не удаляется. Для ключа, защищённого парольной фразой, рядом нужен файл .pub и загруженный SSH-агент.
settings-cloud-railway-browse = Обзор…
# Заголовок системного диалога выбора файла.
settings-cloud-railway-choose-key = Выберите приватный SSH-ключ
settings-cloud-railway-install = Установить Herdr на VM, если его нет
settings-cloud-railway-create = Подключиться и настроить
settings-cloud-railway-busy = Дождитесь завершения текущего действия Railway.
settings-cloud-railway-key-needed = Сгенерируйте ключ или укажите путь к существующему.
settings-cloud-railway-connecting = Подключение { $name }. Ход выполнения виден в выборе устройства.
settings-cloud-railway-no-window = Откройте главное окно Sheprd, чтобы настроить VM.

## Устройства Railway: машина и используемый ключ.

settings-cloud-railway-devices = Устройства Railway
settings-cloud-railway-device = { $machine } · { $key }
settings-cloud-railway-device-key-missing = { $machine } · { $key } · файл ключа отсутствует
