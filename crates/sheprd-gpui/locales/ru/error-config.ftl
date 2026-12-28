# Настройки, которые не удалось загрузить, проверить или изменить. Слова вроде
# theme, chat.max_width или devices.<id> — это ключи и таблицы конфигурации,
# записанные так же, как в файле конфигурации. $table — таблица конфигурации,
# например font, terminal_font или zen; $error — нижележащая ошибка.

# $device — ID сохранённого устройства.
error-config-device-theme = devices.{ $device }.theme: { $error }
error-config-empty-font-fallback = Семейства { $table }.fallback не должны быть пустыми
error-config-empty-font-family = { $table }.family не должно быть пустым
error-config-empty-theme = theme не должно быть пустым
error-config-invalid-chat-width = chat.max_width должен быть 0 (на всю ширину) или 320–4000 логических пикселей
error-config-invalid-code-table = code должен быть TOML-таблицей
# $device — ID, указанный в конфигурации, в кавычках.
error-config-invalid-device-id = devices.{ $device } не является ID сохранённого устройства
error-config-invalid-devices-table = devices и каждый devices.<id> должны быть таблицами
error-config-invalid-edge-light-color = edge_light.color должен быть auto или #RRGGBB
error-config-invalid-edge-light-trail = edge_light.trail должен быть 5–50 процентов
error-config-invalid-edge-light-width = edge_light.width должен быть 1–12 пикселей
error-config-invalid-favorite-themes = favorite_themes должен быть списком имён тем
error-config-invalid-font-size = { $table }.size должен быть конечным числом от 8 до 48 логических пикселей
error-config-invalid-font-weight = { $table }.weight должен быть именем насыщенности, например "medium", или числом от 100 до 900
# $host — имя хоста, а $value — цвет из конфигурации, оба в кавычках.
error-config-invalid-host-color = sidebar.hosts.{ $host } должен быть цветом #rgb или #rrggbb, а не { $value }
error-config-invalid-line-height = { $table }.line_height должен быть конечным числом от 1 до 2 размеров шрифта
error-config-invalid-long-text = chat.long_*_chars должен быть 1–99999, а chat.long_*_lines — 1–999
error-config-invalid-sidebar-gap = layout.sidebar_gap должен быть конечным числом от 0 до 64 логических пикселей
# $key — ключ конфигурации боковой панели; $max — его максимальное значение.
error-config-invalid-sidebar-metric = sidebar.{ $key } должен быть конечным числом от 0 до { $max } логических пикселей
error-config-invalid-sound-volume = sound.volume должен быть от 0 до 100
# $key — ключ конфигурации терминала, например padding.
error-config-invalid-terminal-padding = terminal.{ $key } должен быть одним числом или парой чисел, каждое конечное и от 0 до 64 логических пикселей
error-config-invalid-theme-pair = тема, следующая за системой, должна указывать обе стороны: light:ИМЯ,dark:ИМЯ
error-config-invalid-theme-path = theme должно быть именем, абсолютным путём или путём с ~/
error-config-invalid-undo-close-seconds = undo_close_tab.seconds должен быть от 1 до 60
error-config-invalid-usage-table = usage должен быть TOML-таблицей
error-config-invalid-wizz-shake = chat.wizz_shake должен быть от 0 до 100
error-config-invalid-zen-font-size = zen.font_size должен быть конечным числом от 8 до 48 логических пикселей
error-config-invalid-zen-width = zen.width должен быть от 20 до 1000 столбцов или процентом от "10%" до "100%"
# $key — ключ конфигурации с точками.
error-config-key-not-table = { $key }: часть этого ключа содержит значение, а не таблицу; сначала удалите эту часть
# $original — старый файл конфигурации; $local — локальный файл, в который он переносится.
error-config-migration-conflict = Не удалось перенести { $original }: { $local } уже содержит другие настройки. Объедините старые настройки с локальным файлом, затем удалите старый конфиг; он будет создан заново.
# $key is the config key an edit named.
error-config-person-only = { $key } может изменить только пользователь в «Настройки > Общие > Автоматические перемещения»
error-config-preferences-not-object = preferences должен быть объектом
# Строка файла темы терминала. $line — номер строки, $key — цвет, который она задаёт.
error-config-theme-line = строка { $line }: { $key }: { $error }
# $name — имя темы в кавычках; $directories — каталоги, в которых выполнялся поиск.
error-config-theme-not-found = тема { $name } не найдена в { $directories }
# $limit — максимальное число устройств в таблице.
error-config-too-many-devices = [devices] должен содержать не более { $limit } устройств
error-config-too-many-font-fallbacks = { $table }.fallback должен содержать не более 8 семейств
# $keys — ключи конфигурации через запятую.
error-config-unknown-keys = В Sheprd нет настройки { $keys }; все настройки перечислены в config-gpui.toml
# $name — имя раскладки в том виде, как оно записано в конфигурации, в кавычках.
error-config-unknown-layout = Неизвестная раскладка боковой панели { $name }

# Строка цветов темы терминала, которую не удалось разобрать.
error-config-theme-parse-invalid-color = ожидается шестизначный RGB hex-цвет (необязательно с префиксом #)
error-config-theme-parse-invalid-hex = некорректный hex-цвет
error-config-theme-parse-missing-palette-color = ожидается index=color
error-config-theme-parse-palette-index = индекс палитры должен быть от 0 до 255

# Таблица [ssh]: хосты, ключ которых приложение не проверяет.
error-config-ssh-invalid-table = ssh должен быть таблицей, а ssh.skip_host_key_verification — списком SSH-целей
# $target — запись в том виде, как она записана в конфигурации, в кавычках.
error-config-ssh-invalid-target = ssh.skip_host_key_verification: { $target } не является SSH-целью
# $limit — максимальное число хостов в списке.
error-config-ssh-too-many = ssh.skip_host_key_verification должен содержать не более { $limit } хостов

# $name — имя раскладки в том виде, как оно записано в конфигурации, в кавычках.
error-config-tab-layout-unknown = Неизвестная раскладка вкладок { $name }

error-config-invalid-inbox-undo = inbox.undo_ms должен быть от 0 до 10000
error-config-invalid-scrollbar-grab-width = scrollbar_grab_width должен быть от 8 до 48 логических пикселей
error-config-invalid-scrollbar-width = scrollbar_width должен быть от 2 до 12 логических пикселей
error-config-invalid-project-size-table = project_size должен быть таблицей TOML
