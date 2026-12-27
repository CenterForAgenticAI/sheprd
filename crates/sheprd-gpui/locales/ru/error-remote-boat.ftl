# Песочницы Boat как облачные устройства. $detail — текст от Boat, сохраняется
# как есть; $error — причина сбоя; $id — идентификатор песочницы в Boat.

# $field — имя настройки, например boat.api_url.
error-remote-boat-url = { $field } должен быть https (http только на loopback), без учётных данных, query и fragment.
error-remote-boat-missing-key = Boat нужен API-ключ. Сохраните его в Настройки > Облачные устройства.
error-remote-boat-authentication = Boat отклонил API-ключ.
error-remote-boat-forbidden = Boat отказал в доступе. Проверьте права API-ключа и доступ к песочницам.
# $code — код состояния HTTP, например 500.
error-remote-boat-status = Запрос к Boat не удался (HTTP { $code })
error-remote-boat-status-message = Запрос к Boat не удался (HTTP { $code }): { $detail }
error-remote-boat-network = Сетевой запрос к Boat не удался или превысил время ожидания.
error-remote-boat-read = Не удалось прочитать ответ Boat в пределах лимита размера/времени.
error-remote-boat-size = Ответ Boat превысил лимит размера.
error-remote-boat-json = Некорректный JSON-ответ от Boat.
error-remote-boat-header = Некорректный HTTP-заголовок от Boat.
error-remote-boat-sandbox = Ошибка песочницы Boat: { $detail }
error-remote-boat-deleted = Песочница Boat была удалена.
error-remote-boat-start-timeout = Песочница Boat не запустилась в течение 10 минут.
error-remote-boat-cancelled = Отменено.
# $path — файл, в котором хранится запрос на создание до его завершения.
error-remote-boat-pending-io = Не удалось сохранить или прочитать ожидающее создание Boat в { $path }: { $error }
error-remote-boat-pending-busy = Другой процесс Sheprd уже создаёт или восстанавливает песочницу Boat для этой учётной записи.
error-remote-boat-pending-expired = Ожидающее создание Boat слишком старое для безопасного повтора. Проверьте песочницу в панели Boat, прежде чем удалять ожидающий запрос в Настройки > Облачные устройства > Boat.
error-remote-boat-pending-creation = Создание Boat могло завершиться успешно. Используйте «Восстановить создание» в Настройки > Облачные устройства > Boat, чтобы повторить сохранённый запрос: { $error }
error-remote-boat-clock = Не удалось прочитать системные часы для восстановления создания Boat: { $error }
error-remote-boat-gateway = Boat вернул данные подключения по SSH, которые это приложение не понимает.
error-remote-boat-ssh-missing = Для устройств Boat нужны ssh и ssh-keygen в PATH; один из них не удалось запустить.
error-remote-boat-ssh-key = Не удалось создать или прочитать SSH-ключ Boat.
error-remote-boat-ssh-keygen = ssh-keygen не смог создать SSH-ключ Boat.
error-remote-boat-gateway-file = Не удалось подготовить SSH-команду для Boat.
error-remote-boat-save-device = Песочница Boat { $id } существует, но её устройство не удалось сохранить: { $error }. Сохраните этот ID, чтобы восстановить песочницу.
error-remote-boat-setup = Песочница Boat { $id } сохранена. Используйте «Завершить настройку» в Настройки > Облачные устройства > Boat, чтобы повторить: { $error }
# [boat] — таблица конфигурации.
error-remote-boat-account = Это устройство принадлежит учётной записи Boat, которая больше не настроена в [boat].
error-remote-boat-key-file = Не удалось загрузить закрытый SSH-ключ Boat: { $error }
