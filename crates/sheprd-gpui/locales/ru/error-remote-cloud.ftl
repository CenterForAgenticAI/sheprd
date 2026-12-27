# Ошибки, общие для всех облачных провайдеров: сохранённые облачные
# устройства, образы песочниц, собранные из рецепта проекта, и exec-поток,
# через который приложение проксирует оболочку песочницы. $path — файл,
# $error — текст системной ошибки.

error-remote-cloud-catalog = Не удалось обновить { $path }: { $error }
error-remote-cloud-json = Некорректные сохранённые облачные устройства.
# $path — имя файла сохранённых облачных устройств.
error-remote-cloud-invalid-catalog = { $path } имеет некорректный формат.
error-remote-cloud-invalid-device = Некорректное облачное устройство.
error-remote-cloud-invalid-target = Некорректная облачная цель.
error-remote-cloud-missing = Облачное устройство больше не сохранено.
error-remote-cloud-state-directory = Нет каталога состояния для сохранённых облачных устройств.
# $worker — фоновый рабочий процесс, который остановился.
error-remote-cloud-worker = { $worker ->
    [destroy] Фоновый процесс удаления облачного устройства остановился.
    [image-build] Фоновый процесс сборки облачного образа остановился.
    [image-reset] Фоновый процесс сброса облачного образа остановился.
    [job] Фоновый процесс облачных задач остановился.
    [settings] Фоновый процесс настроек облака остановился.
   *[setup] Фоновый процесс настройки облака остановился.
    [sign-in] Фоновый процесс входа в облако остановился.
}
error-remote-cloud-process = Не удалось запустить команду для подключения к машине.
error-remote-cloud-cancelled = Отменено.
# $detail — конец вывода установщика или проверки на машине.
error-remote-cloud-install = Не удалось установить Herdr: { $detail }
# $detail — конец вывода установщика herdr-core на машине.
error-remote-cloud-install-core = Не удалось установить Herdr: не удалось установить herdr-core: { $detail }
error-remote-cloud-install-core-unknown = Не удалось установить Herdr: не удалось установить herdr-core
error-remote-cloud-install-missing = Не удалось установить Herdr: установщик завершился, но Herdr не найден по ожидаемым путям
error-remote-cloud-install-no-curl = Не удалось установить Herdr: на машине нет curl; добавьте его в образ или установите Herdr вручную
error-remote-cloud-install-no-output = Не удалось установить Herdr: установщик не завершился
error-remote-cloud-install-unreachable = Не удалось установить Herdr: удалённая команда не смогла подключиться к машине
# Herdr отсутствует, а установку отклонили. $machine — имя облачной машины;
# $retry подсказывает, как предложение настройки провайдера устанавливает Herdr.
# "Install Herdr" и "Finish setup" — элементы управления формы настройки.
error-remote-cloud-install-not-installed = Не удалось установить Herdr: Herdr не установлен на { $machine }; { $retry ->
        [add] добавьте его и попробуйте снова
        [allow] разрешите установку и попробуйте снова
        [finish-setup] включите Install Herdr и нажмите Finish setup
       *[enable] включите Install Herdr и повторите попытку
    }
error-remote-cloud-install-not-installed-unnamed = Не удалось установить Herdr: Herdr не установлен на машине; { $retry ->
        [add] добавьте его и попробуйте снова
        [allow] разрешите установку и попробуйте снова
        [finish-setup] включите Install Herdr и нажмите Finish setup
       *[enable] включите Install Herdr и повторите попытку
    }
error-remote-cloud-install-timeout = Установка Herdr не завершилась в течение 5 минут.
error-remote-cloud-unavailable = Облачные устройства недоступны в Windows.

error-remote-cloud-image-busy = Уже выполняется другая сборка этого образа; дождитесь её завершения.
error-remote-cloud-image-cancelled = Отменено.
error-remote-cloud-image-catalog = Не удалось обновить { $path }: { $error }
# $provider — имя облачного провайдера, например Daytona. COPY и ADD —
# инструкции Dockerfile.
error-remote-cloud-image-context = { $provider } пока не поддерживает копирование файлов в образ: удалите строки COPY и ADD из рецепта или используйте контейнер.
error-remote-cloud-image-devcontainer = Определение dev container содержит некорректный JSON.
# $path — имя файла записей образов песочниц.
error-remote-cloud-image-field-catalog = { $path } имеет некорректный формат.
error-remote-cloud-image-field-context-path = Некорректен путь к файлу вне контекста сборки.
error-remote-cloud-image-field-devcontainer-image = Некорректен образ dev container.
error-remote-cloud-image-field-file-name = Некорректно имя файла, которое не является UTF-8.
error-remote-cloud-image-field-projects = Образы песочниц сохраняются для слишком большого числа проектов.
error-remote-cloud-image-field-project-path = Некорректен путь вне проекта.
error-remote-cloud-image-host = Не удалось прочитать рецепт проекта с его хоста.
error-remote-cloud-image-json = Некорректные записи образов песочниц.
# $path — файл в проекте, например .devcontainer/Dockerfile.
error-remote-cloud-image-missing = В рецепте указан { $path }, которого нет в проекте.
error-remote-cloud-image-state-directory = Нет каталога состояния для образов песочниц.
error-remote-cloud-image-too-large = В рецепте проекта больше файлов, чем допускает сборка образа.
error-remote-cloud-image-truncated = Рецепт проекта изменился во время чтения; попробуйте ещё раз.
error-remote-cloud-image-unknown = У этого приложения нет записи об образе этого проекта.
error-remote-cloud-image-unsupported-compose = Рецепт этого проекта использует dev container, описанный через Docker Compose, что не поддерживается для образов песочниц.
error-remote-cloud-image-unsupported-no-build = Рецепт этого проекта использует dev container без образа и без Dockerfile, что не поддерживается для образов песочниц.
error-remote-cloud-image-unsupported-provider = Рецепт этого проекта использует провайдера, который не хранит образы, что не поддерживается для образов песочниц.

error-remote-cloud-socket-url = Некорректен адрес exec-потока.
error-remote-cloud-socket-connect = Не удалось подключиться к exec-потоку.
error-remote-cloud-socket-tls = Не удалось настроить TLS для exec-потока.
error-remote-cloud-socket-stream = Ошибка exec-потока.
error-remote-cloud-socket-header = Некорректный заголовок exec-потока.
error-remote-cloud-socket-header-name = Некорректное имя заголовка exec-потока.
error-remote-cloud-socket-closed = Exec-поток закрылся до завершения команды.

# Что отклонил облачный провайдер (для всех провайдеров). $key — настройка,
# например daytona.api_url, или переменная окружения. Каждая ветка $value —
# целое предложение; Azure, Boat, boxd, Coder, Daytona, OpenSandbox и Sprites —
# названия продуктов, а execd — имя программы.
error-remote-cloud-value-invalid-key = Некорректное значение: { $key }.
error-remote-cloud-value-invalid = { $value ->
   *[account] Некорректная учётная запись.
    [azure-access-token] Некорректный токен доступа Azure.
    [azure-client-secret] Некорректный секрет клиента Azure.
    [azure-device-account] Некорректная сохранённая учётная запись устройства Azure.
    [azure-sandbox-endpoint] Некорректная конечная точка песочницы Azure.
    [azure-sandbox-id] Некорректный ID песочницы Azure.
    [azure-ssh-public-key] Некорректный открытый SSH-ключ Azure.
    [boat-api-key] Некорректный API-ключ Boat.
    [boat-auto-stop] Некорректное значение boat.auto_stop (never или 1–2592000 секунд).
    [boat-pending] Некорректное ожидающее создание Boat.
    [boat-pending-path] Некорректный путь ожидающего создания Boat.
    [boat-pending-size] Некорректный размер ожидающего создания Boat.
    [boat-sandbox-id] Некорректный ID песочницы Boat.
    [boat-ssh-private-key] Некорректный закрытый SSH-ключ Boat.
    [boat-ssh-public-key] Некорректный открытый SSH-ключ Boat.
    [boxd-api-key] Некорректный API-ключ boxd.
    [boxd-machine] Некорректная машина boxd.
    [coder-identifier] Некорректный идентификатор Coder.
    [coder-workspace] Некорректное рабочее пространство Coder.
    [container-engine] Некорректный движок контейнеров.
    [daytona-api-key] Некорректный API-ключ Daytona.
    [daytona-sandbox-id] Некорректный ID песочницы Daytona.
    [daytona-snapshot] Некорректное имя снапшота Daytona.
    [exec-session-id] Некорректный ID exec-сессии.
    [execd-endpoint] Некорректная конечная точка execd.
    [opensandbox-api-key] Некорректный API-ключ OpenSandbox.
    [remote-command] Некорректная удалённая команда.
    [sandbox-id] Некорректный ID песочницы.
    [sprite-name] Некорректное имя sprite.
    [sprite-prefix] Некорректный префикс sprite.
    [sprites-api-token] Некорректный API-токен Sprites.
    [workspace-name] Некорректное имя рабочего пространства.
}
error-remote-cloud-value-encoding-key = { $key } должен быть в UTF-8.
error-remote-cloud-value-encoding = { $value ->
   *[account] Учётная запись должна быть в UTF-8.
    [azure-access-token] Токен доступа Azure должен быть в UTF-8.
    [azure-client-secret] Секрет клиента Azure должен быть в UTF-8.
    [azure-device-account] Сохранённая учётная запись устройства Azure должна быть в UTF-8.
    [azure-sandbox-endpoint] Конечная точка песочницы Azure должна быть в UTF-8.
    [azure-sandbox-id] ID песочницы Azure должен быть в UTF-8.
    [azure-ssh-public-key] Открытый SSH-ключ Azure должен быть в UTF-8.
    [boat-api-key] API-ключ Boat должен быть в UTF-8.
    [boat-auto-stop] Значение boat.auto_stop (never или 1–2592000 секунд) должно быть в UTF-8.
    [boat-pending] Ожидающее создание Boat должно быть в UTF-8.
    [boat-pending-path] Путь ожидающего создания Boat должен быть в UTF-8.
    [boat-pending-size] Размер ожидающего создания Boat должен быть в UTF-8.
    [boat-sandbox-id] ID песочницы Boat должен быть в UTF-8.
    [boat-ssh-private-key] Закрытый SSH-ключ Boat должен быть в UTF-8.
    [boat-ssh-public-key] Открытый SSH-ключ Boat должен быть в UTF-8.
    [boxd-api-key] API-ключ boxd должен быть в UTF-8.
    [boxd-machine] Машина boxd должна быть в UTF-8.
    [coder-identifier] Идентификатор Coder должен быть в UTF-8.
    [coder-workspace] Рабочее пространство Coder должно быть в UTF-8.
    [container-engine] Движок контейнеров должен быть в UTF-8.
    [daytona-api-key] API-ключ Daytona должен быть в UTF-8.
    [daytona-sandbox-id] ID песочницы Daytona должен быть в UTF-8.
    [daytona-snapshot] Имя снапшота Daytona должно быть в UTF-8.
    [exec-session-id] ID exec-сессии должен быть в UTF-8.
    [execd-endpoint] Конечная точка execd должна быть в UTF-8.
    [opensandbox-api-key] API-ключ OpenSandbox должен быть в UTF-8.
    [remote-command] Удалённая команда должна быть в UTF-8.
    [sandbox-id] ID песочницы должен быть в UTF-8.
    [sprite-name] Имя sprite должно быть в UTF-8.
    [sprite-prefix] Префикс sprite должен быть в UTF-8.
    [sprites-api-token] API-токен Sprites должен быть в UTF-8.
    [workspace-name] Имя рабочего пространства должно быть в UTF-8.
}
