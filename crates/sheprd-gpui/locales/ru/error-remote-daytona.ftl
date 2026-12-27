# Песочницы Daytona как облачные устройства. $detail — текст от Daytona,
# сохраняется как есть. [daytona] — таблица конфигурации; api_url — её ключ.

# $field — имя настройки, например daytona.api_url.
error-remote-daytona-url = { $field } должен быть https (http только на loopback), без учётных данных, query и fragment.
error-remote-daytona-missing-key = Daytona нужен API-ключ. Сохраните его в Настройки > Облачные устройства.
error-remote-daytona-authentication = Daytona отклонил API-ключ.
error-remote-daytona-forbidden = Daytona отказал в доступе. Проверьте права API-ключа.
# $code — код состояния HTTP, например 500.
error-remote-daytona-status = Запрос к Daytona не удался (HTTP { $code })
error-remote-daytona-status-message = Запрос к Daytona не удался (HTTP { $code }): { $detail }
error-remote-daytona-network = Сетевой запрос к Daytona не удался или превысил время ожидания.
error-remote-daytona-read = Не удалось прочитать ответ Daytona в пределах лимита размера/времени.
error-remote-daytona-size = Ответ Daytona превысил лимит размера.
error-remote-daytona-json = Некорректный JSON-ответ от Daytona.
error-remote-daytona-header = Некорректный заголовок авторизации Daytona.
error-remote-daytona-sandbox = Ошибка песочницы Daytona: { $detail }
error-remote-daytona-deleted = Песочница Daytona была удалена.
error-remote-daytona-snapshot = Daytona не смог собрать снапшот: { $detail }
error-remote-daytona-start-timeout = Песочница Daytona не запустилась в течение 10 минут.
error-remote-daytona-cancelled = Отменено.
error-remote-daytona-gateway = Daytona вернул SSH-команду, которую это приложение не понимает.
error-remote-daytona-ssh-missing = Для устройств Daytona нужен ssh в PATH; его не удалось запустить.
error-remote-daytona-gateway-file = Не удалось подготовить SSH-команду для шлюза Daytona.
error-remote-daytona-account = Это устройство принадлежит учётной записи Daytona, которая больше не настроена в [daytona] api_url.
