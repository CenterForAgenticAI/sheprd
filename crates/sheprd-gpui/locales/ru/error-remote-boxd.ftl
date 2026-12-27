# Машины boxd как облачные устройства. boxd — название продукта, пишется
# строчными. $detail — текст от API boxd, сохраняется как есть. [boxd] —
# таблица конфигурации; api_url — её ключ.

# $field — имя настройки, например boxd.api_url.
error-remote-boxd-url = { $field } должен быть origin https (http только на loopback), без учётных данных, пути, query и fragment.
error-remote-boxd-missing-key = boxd нужен API-ключ. Сохраните его в Настройки > Облачные устройства.
error-remote-boxd-authentication = boxd отклонил API-ключ.
error-remote-boxd-forbidden = boxd отказал в доступе. Проверьте организацию API-ключа.
# $name — имя или ID машины.
error-remote-boxd-gone = Машина boxd { $name } больше не существует.
error-remote-boxd-failed = Машина boxd { $name } завершилась с ошибкой и не может запуститься.
error-remote-boxd-not-ready = Машина boxd { $name } не запустилась вовремя.
# $code — код статуса gRPC, например 5.
error-remote-boxd-status-grpc = Запрос к boxd не удался (статус gRPC { $code })
error-remote-boxd-status-grpc-message = Запрос к boxd не удался (статус gRPC { $code }): { $detail }
# $code — код состояния HTTP, например 502.
error-remote-boxd-status-http = Запрос к boxd не удался (HTTP { $code })
error-remote-boxd-network = Сетевой запрос к boxd не удался или превысил время ожидания.
error-remote-boxd-read = Не удалось прочитать ответ boxd в пределах лимита размера/времени.
error-remote-boxd-size = Ответ boxd превысил лимит размера.
error-remote-boxd-wire = Некорректный ответ API boxd.
error-remote-boxd-header = Некорректный заголовок авторизации boxd.
error-remote-boxd-stream = Поток exec boxd завершился с ошибкой.
error-remote-boxd-output = Не удалось записать вывод команды.
error-remote-boxd-executable = Не удалось найти исполняемый файл этого приложения для проксирования.
error-remote-boxd-cancelled = Отменено.
error-remote-boxd-account = Это устройство принадлежит учётной записи boxd, которая больше не настроена в [boxd] api_url.
