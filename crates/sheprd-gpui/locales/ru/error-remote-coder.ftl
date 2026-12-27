# Рабочие пространства Coder как облачные устройства. $detail — текст от
# Coder, сохраняется как есть. [coder] — таблица конфигурации; url и cli —
# её ключи.

# $field — имя настройки, например coder.url.
error-remote-coder-url = { $field } должен быть https (http только на loopback), без учётных данных, query и fragment.
# $key — отсутствующая настройка [coder], например url или oauth_client_id.
error-remote-coder-missing = Для Coder нужен { $key }. Укажите его в Настройки > Облачные устройства.
error-remote-coder-authentication = Требуется вход в Coder.
error-remote-coder-client = Coder отклонил секрет OAuth-клиента. Скопируйте секрет OAuth2-приложения из Coder в Настройки > Облачные устройства и войдите снова.
error-remote-coder-forbidden = Coder отказал в доступе. Проверьте права вашей учётной записи для этого шаблона.
# $code — код состояния HTTP, например 500.
error-remote-coder-status = Запрос к Coder не удался (HTTP { $code })
error-remote-coder-status-message = Запрос к Coder не удался (HTTP { $code }): { $detail }
error-remote-coder-network = Сетевой запрос к Coder не удался или превысил время ожидания.
error-remote-coder-read = Не удалось прочитать ответ Coder в пределах лимита размера/времени.
error-remote-coder-size = Ответ Coder превысил лимит размера.
error-remote-coder-json = Некорректный JSON-ответ от Coder.
error-remote-coder-header = Некорректный заголовок авторизации Coder.
# $address — локальный адрес, на котором ожидается перенаправление входа, например 127.0.0.1:8085.
error-remote-coder-listen = Не удалось ожидать перенаправление входа Coder на { $address }.
error-remote-coder-redirect = Не удалось прочитать перенаправление входа Coder.
error-remote-coder-cancelled = Вход в Coder был отменён.
error-remote-coder-timeout = Время ожидания входа в Coder истекло. Войдите снова.
# $detail — ошибка OAuth, которую вернул Coder, например access_denied.
error-remote-coder-authorization = Coder не авторизовал этот вход ({ $detail }).
error-remote-coder-token = Некорректный ответ с токеном Coder.
error-remote-coder-random = Не удалось сгенерировать случайный секрет для входа.
error-remote-coder-workspace = Ошибка рабочего пространства Coder: { $detail }
error-remote-coder-deleted = Рабочее пространство Coder было удалено.
error-remote-coder-build-timeout = Рабочее пространство Coder не стало готово в течение 10 минут.
error-remote-coder-delete-timeout = Рабочее пространство Coder не было удалено в течение 10 минут. Проверьте его в Coder.
error-remote-coder-cli = CLI coder не найден. Установите его или укажите путь в [coder] cli.
error-remote-coder-deployment = Это устройство принадлежит развёртыванию Coder, которое больше не настроено в [coder] url.
# $path — файл; $error — текст системной ошибки.
error-remote-coder-catalog = Не удалось обновить { $path }: { $error }
# $worker — фоновый рабочий процесс, который остановился. Coder — название
# продукта.
error-remote-coder-worker = { $worker ->
    [destroy] Фоновый процесс удаления Coder остановился.
    [image-build] Фоновый процесс сборки образа Coder остановился.
    [image-reset] Фоновый процесс сброса образа Coder остановился.
    [job] Фоновый процесс задач Coder остановился.
    [settings] Фоновый процесс настроек Coder остановился.
   *[setup] Фоновый процесс настройки Coder остановился.
    [sign-in] Фоновый процесс входа Coder остановился.
}
# $name — отображаемое имя шаблона; $matches — список совпавших шаблонов.
error-remote-coder-ambiguous-template = Несколько шаблонов Coder отображаются как { $name } ({ $matches }); укажите шаблон по имени или ID.
# $available — список шаблонов развёртывания по именам.
error-remote-coder-template = В Coder нет шаблона с именем { $name }; доступны: { $available }.
# --template — параметр командной строки.
error-remote-coder-template-unnamed = В Coder несколько шаблонов ({ $available }); укажите один с помощью --template.
# $template — имя шаблона; $available — список его пресетов.
error-remote-coder-preset = У шаблона Coder { $template } нет пресета с именем { $name }; доступны: { $available }.
