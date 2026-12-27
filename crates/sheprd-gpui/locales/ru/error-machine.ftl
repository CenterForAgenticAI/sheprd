# Почему машина не смогла запуститься или измениться; показывается на её вкладке и в настройках.

error-machine-agent-accessibility = Агент Sheprd пока не может отправлять ввод. В машине разрешите его в Системные настройки > Конфиденциальность и безопасность > Универсальный доступ.
error-machine-agent-io = Потеряно соединение с агентом Sheprd: { $error }
error-machine-agent-not-ready = Рабочий стол агента Sheprd ещё не готов: { $message }
error-machine-agent-not-running = { $name } не запущен. Сначала откройте его.
error-machine-agent-picture = Агент Sheprd прислал снимок экрана, который это приложение не может прочитать.
error-machine-agent-reply = Агент Sheprd прислал ответ, который это приложение не может прочитать. Он может быть старее или новее этого приложения: установите его снова с диска агента Sheprd на его рабочем столе.
error-machine-agent-refused = Агент Sheprd отказался: { $message }
error-machine-agent-screen-recording = Агент Sheprd пока не видит экран. В машине разрешите его в Системные настройки > Конфиденциальность и безопасность > Запись экрана и системного звука.
error-machine-agent-too-large = Сообщение размером { $bytes } байт превышает предел.
error-machine-agent-unreachable = Агент Sheprd не отвечает в { $name } ({ $reason }). Чтобы установить его, дважды щёлкните «Установить агент Sheprd.pkg» на диске агента Sheprd на его рабочем столе.
error-machine-agent-unsupported = Агент Sheprd не поддерживает эту операцию: { $message }
error-machine-busy = { $name } используется. Сначала выключите его.
error-machine-cpus = На этом Mac машине нужно от { $min } до { $max } процессоров.
error-machine-delete = Невозможно удалить { $path }: { $error }
error-machine-exists = { $name } уже существует.
error-machine-framework = Виртуализация отказала этой машине: { $message }
error-machine-hardware = Эта машина сделана для оборудования, которого у этого Mac нет.
error-machine-image-not-found = Нет образа с именем { $name }.
error-machine-install-cancelled = Остановлено. Загрузка сохранена, поэтому повторная попытка продолжит с того же места.
error-machine-install-checksum-mismatch = Загруженный образ не совпал с ожидаемой контрольной суммой SHA-256 ({ $actual } вместо { $expected }). Файл удалён; попробуйте снова.
error-machine-install-download = Невозможно загрузить macOS: { $error }
error-machine-install-failed = macOS не установился: { $message }
error-machine-install-fetch = Невозможно спросить у Apple, какую macOS запускает этот Mac: { $message }
error-machine-install-image-format = Невозможно подготовить образ диска Linux: { $message }.
error-machine-install-incomplete = Загрузка остановилась на { $got } из { $expected } ГБ. Попробуйте снова, чтобы завершить.
error-machine-install-no-room = Для создания машины нужно { $needed } ГБ свободного места на этом Mac — для загрузки и установленной из неё macOS, а доступно { $free } ГБ. Освободите место и попробуйте снова.
error-machine-install-not-supported = Этот Mac не может запустить macOS, которую Apple предлагает для виртуальных Mac.
error-machine-install-status = Сервер Apple ответил { $status }. Попробуйте позже.
error-machine-install-unknown-image = Нет образа Linux с именем { $image }.
error-machine-invalid-display = Дисплей — это fit или размер вроде 1920x1200.
error-machine-invalid-metadata = Невозможно прочитать метаданные машины по адресу { $path }: { $reason }.
error-machine-invalid-name = Имя машины состоит из букв, цифр, '-' и '_' и начинается с буквы или цифры.
error-machine-memory = На этом Mac машине нужно от { $min } до { $max } ГБ памяти.
error-machine-memory-budget = Недостаточно памяти хоста для запуска этой машины (запрошено { $requested } ГБ при уже выделенных { $allocated } ГБ из доступных { $budget } ГБ).
error-machine-no-state-dir = Нет каталога состояния, где хранить машины.
error-machine-not-installed = По адресу { $path } нет установленной машины.
error-machine-read = Невозможно прочитать { $path }: { $error }
error-machine-suspended = { $name } приостановлен. Сначала выключите его или забудьте сохранённое состояние.
error-machine-unsupported = Этот компьютер не может запускать виртуальные машины.
error-machine-unsupported-capability = { $name } не поддерживает { $capability }.
error-machine-write = Невозможно записать { $path }: { $error }

error-machine-name-mismatch = Откройте { $installed } вместо { $requested }, чтобы использовать установленное имя машины.

error-machine-capacity = Нет свободных слотов ВМ: { $in_use } из { $limit } используются. Дождитесь остановки ВМ или повторно используйте незарезервированную запущенную ВМ.

error-machine-remote-answer = Ответ от { $host } не похож на то, что отправляет Sheprd: { $error }
error-machine-remote-base64 = Изображение с другого компьютера не является корректным base64: { $error }
error-machine-remote-decode = Невозможно прочитать снимок экрана: { $error }
error-machine-remote-encode = Невозможно закодировать кадр: { $error }
error-machine-remote-missing = На { $host } не установлен Sheprd.
error-machine-remote-not-png = Изображение с другого компьютера не является PNG размером, который он заявляет.
error-machine-remote-not-running = Sheprd не запущен на { $host }, поэтому его виртуальные машины нельзя запустить.
error-machine-remote-refused = { $host } ответил: { $message }
error-machine-remote-request = Запрос к { $host } не удалось записать: { $error }
error-machine-remote-run = Невозможно связаться с { $host }: { $error }
error-machine-remote-too-large = Ответ от { $host } больше, чем может быть изображение.
error-machine-remote-too-old = Sheprd на { $host } слишком стар, чтобы одалживать виртуальные машины. Обновите его там.

error-machine-install-another = Другое приложение на этом компьютере, например меню-бар ВМ, уже создаёт машину. Попробуйте снова, когда оно закончит.
error-machine-service-lost = Служба виртуальных машин остановилась, а вместе с ней и машины.
error-machine-service-missing = В этой сборке Sheprd нет службы виртуальных машин.
error-machine-service-setup = Не удалось настроить службу виртуальных машин: { $error }
error-machine-service-silent = Служба виртуальных машин не отвечает.
