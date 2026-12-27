# Устройства окна: подключение, переключение и сохранение выбранного.
# Ошибки показываются в строке статуса главного окна.

# Причина, показываемая при переподключении, если соединение ничего не сообщило.
endpoint-connection-lost = соединение потеряно
# Состояние устройства в выборе устройств. «Требуется обновление Herdr» —
# Herdr устройства слишком стар для этого приложения; «требуется обновление
# приложения» — приложение слишком старо для него.
endpoint-status =
    { $state ->
        [disabled] отключено
        [stopped] остановлено
        [detached] отсоединено
        [daemon-outdated] Требуется обновление Herdr
        [client-outdated] требуется обновление приложения
        [reconnecting] переподключение
        [online] онлайн
       *[connecting] подключение
    }
# Демон скопировал текст в буфер обмена (OSC 52).
endpoint-copied = скопировано в буфер обмена
# $error — причина.
endpoint-save-selection-failed = Сохранить выбор хоста: { $error }
endpoint-catalog-failed = Каталог хостов: { $error }
endpoint-reload-config-failed = Перезагрузить конфиг: { $error }
endpoint-activate-failed = Активировать: { $error }
# $device — имя устройства.
endpoint-activation-failed = { $device }: активация поверхности не удалась или истекло время ожидания
# $reason — что сообщило соединение.
endpoint-activation-failed-because = { $device }: активация поверхности не удалась или истекло время ожидания: { $reason }
endpoint-surface-switching-unsupported = Текущая конечная точка не поддерживает переключение поверхностей
