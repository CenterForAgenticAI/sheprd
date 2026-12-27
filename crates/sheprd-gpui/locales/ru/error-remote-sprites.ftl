# Fly Sprites как облачные устройства. $detail — текст от API Sprites,
# сохраняется как есть. [sprites] — таблица конфигурации; api_url — её ключ.
# Sprite — так в Sprites называется машина.

# $field — имя настройки, например sprites.api_url.
error-remote-sprites-url = { $field } должен быть https (http только на loopback), без учётных данных, query и fragment.
error-remote-sprites-missing-token = Sprites нужен API-токен. Сохраните его в Настройки > Облачные устройства.
error-remote-sprites-authentication = Sprites отклонил API-токен.
error-remote-sprites-forbidden = Sprites отказал в доступе. Проверьте организацию токена.
# $name — имя sprite.
error-remote-sprites-gone = Sprite { $name } больше не существует.
# $code — код состояния HTTP, например 500.
error-remote-sprites-status = Запрос к Sprites не удался (HTTP { $code })
error-remote-sprites-status-message = Запрос к Sprites не удался (HTTP { $code }): { $detail }
error-remote-sprites-network = Сетевой запрос к Sprites не удался или превысил время ожидания.
error-remote-sprites-read = Не удалось прочитать ответ Sprites в пределах лимита размера/времени.
error-remote-sprites-size = Ответ Sprites превысил лимит размера.
error-remote-sprites-json = Некорректный JSON-ответ от Sprites.
error-remote-sprites-header = Некорректный заголовок авторизации Sprites.
error-remote-sprites-output = Не удалось записать вывод команды.
error-remote-sprites-executable = Не удалось найти исполняемый файл этого приложения для проксирования.
error-remote-sprites-cancelled = Отменено.
error-remote-sprites-account = Это устройство принадлежит учётной записи Sprites, которая больше не настроена в [sprites] api_url.
