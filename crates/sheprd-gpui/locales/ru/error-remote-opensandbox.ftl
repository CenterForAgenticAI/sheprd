# Песочницы на self-hosted сервере OpenSandbox как облачные устройства.
# $detail — текст от сервера, сохраняется как есть. [opensandbox] — таблица
# конфигурации; api_url — её ключ.

# $field — имя настройки, например opensandbox.api_url.
error-remote-opensandbox-url = { $field } должен быть https (http только на loopback), без учётных данных, query и fragment.
error-remote-opensandbox-missing-key = OpenSandbox нужен API-ключ. Сохраните его в Настройки > Облачные устройства.
error-remote-opensandbox-authentication = OpenSandbox отклонил API-ключ.
error-remote-opensandbox-forbidden = OpenSandbox отказал в доступе.
# $id — идентификатор песочницы на сервере.
error-remote-opensandbox-gone = Песочница { $id } больше не существует.
error-remote-opensandbox-stopped = Песочница остановилась: { $detail }
error-remote-opensandbox-start-timeout = Песочница не запустилась в течение 5 минут.
# $code — код состояния HTTP, например 500.
error-remote-opensandbox-status = Запрос к OpenSandbox не удался (HTTP { $code })
error-remote-opensandbox-status-message = Запрос к OpenSandbox не удался (HTTP { $code }): { $detail }
error-remote-opensandbox-network = Сетевой запрос к OpenSandbox не удался или превысил время ожидания.
error-remote-opensandbox-read = Не удалось прочитать ответ OpenSandbox в пределах лимита размера/времени.
error-remote-opensandbox-size = Ответ OpenSandbox превысил лимит размера.
error-remote-opensandbox-json = Некорректный JSON-ответ от OpenSandbox.
error-remote-opensandbox-header = Некорректный заголовок запроса OpenSandbox.
error-remote-opensandbox-shell = Оболочка песочницы отклонила команду: { $detail }
error-remote-opensandbox-output = Не удалось записать вывод команды.
error-remote-opensandbox-executable = Не удалось найти исполняемый файл этого приложения для проксирования.
error-remote-opensandbox-cancelled = Отменено.
error-remote-opensandbox-account = Это устройство принадлежит серверу OpenSandbox, который больше не настроен в [opensandbox] api_url.
