# Почему не удалось добавить, сохранить, удалить или найти устройство.
# $status — как завершилась команда Herdr, словами системы; $detail — что она напечатала.

error-devices-adding = Этот хост уже добавляется в другом диалоге «Добавить устройство». Завершите или закройте его, затем повторите.
# $label — имя, под которым сохранено устройство.
error-devices-exists = Этот хост и сессия уже сохранены как «{ $label }».
error-devices-remove = Удаление устройства не удалось ({ $status })
error-devices-remove-detail = Удаление устройства не удалось ({ $status }): { $detail }
error-devices-pause = Приостановка или возобновление устройства не удалось ({ $status })
error-devices-pause-detail = Приостановка или возобновление устройства не удалось ({ $status }): { $detail }
error-devices-rename = Переименование устройства не удалось ({ $status })
error-devices-rename-detail = Переименование устройства не удалось ({ $status }): { $detail }
error-devices-server-restart = Сервер Herdr на этом хосте запущен так, что может не пережить разрыв SSH-соединения, поэтому Herdr должен перезапустить его перед сохранением устройства. Перезапуск остановит выполняющиеся там панели.
error-devices-setup = Сохранение устройства не удалось ({ $status })
error-devices-setup-detail = Сохранение устройства не удалось ({ $status }): { $detail }
error-devices-setup-no-profile = У этого устройства нет сохранённого профиля.
error-devices-setup-label = Имена устройств — не более 128 байт, без управляющих символов.
error-devices-setup-target = Введите цель SSH, например user@hostname или алиас SSH.
error-devices-setup-session = Имена сессий используют буквы, цифры, точки, подчёркивания или дефисы (не более 64 байт), кроме '.' и '..'.
error-devices-setup-state-directory = У Sheprd нет папки состояния.
error-devices-setup-paths = Пути настройки должны быть UTF-8.
error-devices-setup-windows = Настройка устройства в терминале недоступна на Windows.
error-devices-setup-timeout = Сохранение устройства истекло по времени
error-devices-tailscale-json = Tailscale вернул непрочитаемый статус: { $error }
error-devices-tailscale-timeout = Tailscale не ответил вовремя
