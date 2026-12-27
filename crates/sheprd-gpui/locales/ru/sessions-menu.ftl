# Сессии, которые устройство раскрывает в выборе устройств: сессии Herdr на
# этом компьютере или на сохранённом устройстве, а также добавление и удаление.
# Имена устройств и сессий показываются как есть.

# Запущен ли демон сессии.
sessions-menu-running = запущена
sessions-menu-stopped = остановлена
sessions-menu-no-device-sessions = На этом устройстве нет сессий.
sessions-menu-disabled = Отключено
sessions-menu-checking = Проверка…
sessions-menu-no-local-sessions = На этом компьютере нет сессий.
sessions-menu-stopped-note = Остановленные сессии запускают демон при выборе.
sessions-menu-deleting = Удаление…

sessions-menu-add-session = Добавить сессию…
sessions-menu-create-and-connect = Создать и подключиться
# --socket и --dev — параметры командной строки; оставьте как есть.
sessions-menu-unavailable-local = Недоступно с --socket или --dev
sessions-menu-enable-device = Включите это устройство, чтобы управлять сессиями
sessions-menu-device-offline = Будет доступно, когда устройство будет онлайн
sessions-menu-wsl-windows-only = WSL доступен только в Windows

# Почему сессию нельзя удалить.
sessions-menu-wait-for-delete = Дождитесь завершения удаления сессии.
sessions-menu-select-to-delete = Выберите сессию для удаления.
sessions-menu-default-undeletable = Herdr не может удалить сессию по умолчанию.
sessions-menu-management-unavailable = Управление сессиями недоступно для явных сокетов, каталогов разработки или отключённых устройств.
sessions-menu-refresh-first = Обновите список сессий перед удалением.
sessions-menu-profile-uses = Эту сессию использует сохранённый профиль устройства. Удалите или перенастройте этот профиль перед удалением.
sessions-menu-wait-for-list = Дождитесь списка сессий этого устройства перед удалением.
sessions-menu-not-listed = Этой сессии нет в последнем списке устройства.
sessions-menu-device-changed = Устройство изменилось. Откройте выбор сессий снова.
sessions-menu-device-unavailable = Устройство изменилось или недоступно. Откройте выбор сессий снова.

sessions-menu-name-placeholder = Имя сессии
sessions-menu-invalid-name = Используйте 1–64 ASCII-буквы, цифры, точки, подчёркивания или дефисы. Имена «.» и «..» не допускаются.
sessions-menu-exists = Такая сессия уже существует. Выберите её из списка.
sessions-menu-add-title = Добавить сессию
sessions-menu-this-machine = этот компьютер
# $distribution — имя дистрибутива WSL, например Ubuntu.
sessions-menu-wsl = WSL { $distribution }
# $destination — «этот компьютер», SSH-хост или дистрибутив WSL.
sessions-menu-on = На { $destination }
sessions-menu-add-note = Создаёт headless-сессию и подключается к ней. Существующее имя подключит к этой сессии.
sessions-menu-delete-title = Удалить сессию?
# "default" — имя сессии по умолчанию; оставьте как есть.
sessions-menu-delete-note = Herdr остановит эту сессию, завершит её запущенные процессы и удалит сохранённое состояние. Если вы её используете, это окно переключится на default. Это действие нельзя отменить.
sessions-menu-cancel = Отмена
sessions-menu-delete-permanently = Удалить навсегда
