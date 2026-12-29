error-teleport-session-configuration = { $agent } использует нестандартный путь конфигурации сессии; для Teleport нужно явно указать сопоставление на стороне назначения.
error-teleport-session-chat-program-missing = Sheprd на { $host } не найден или слишком старый, чтобы перенести чат. Сначала обновите его там.
error-teleport-session-resume-unconfirmed = { $program } не подтвердил перенос сессии на { $host }; исходная сессия продолжает работать.
error-teleport-session-destination-tabs-open = Старая вкладка на стороне назначения осталась открытой: { $error }
error-teleport-session-arrival =
    { $reason ->
        [full] Слишком много ожидающих прибытий Teleport; сначала перезапустите приложение, чтобы восстановить их.
        [io] Не удалось сохранить прибытие Teleport.
        [json] Некорректная запись о прибытии Teleport.
        [size] Запись о прибытии Teleport превышает лимит размера.
        [unavailable] У приложения нет каталога состояния для долговременного хранения прибытия Teleport.
       *[version] Неподдерживаемая версия записи о прибытии Teleport.
    }
