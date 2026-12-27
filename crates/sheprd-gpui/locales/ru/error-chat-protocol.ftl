# Сбои протокола чата, показываемые, когда чат или удалённое управление
# телефона получает кадр, который не может использовать. Идентификаторы
# записей и разрешений сохраняются так, как их пишет протокол, например EntryId(3).

# $count — сколько занятий может выполняться одновременно.
error-chat-protocol-activity-limit = уже выполняется { $count } занятий
# $bytes — больше всего байт, которые может занять текст занятия.
error-chat-protocol-activity-text = текст занятия превышает { $bytes } байт
# $count — сколько кратких описаний (подсказок от другого агента) чат хранит.
error-chat-protocol-brief-limit = уже сохранено { $count } кратких описаний
error-chat-protocol-brief-not-prompt = запись { $id } не является подсказкой
error-chat-protocol-duplicate-permission = запрос разрешения { $id } уже ожидает ответа
error-chat-protocol-empty-frame = кадр чата пуст
error-chat-protocol-entry-order = добавленная запись { $id } не следует за последней записью { $last }
# $bytes — размер кадра в байтах.
error-chat-protocol-frame-limit = кадр чата размером { $bytes } байт превышает предел
error-chat-protocol-invalid-endpoint = не идентификатор конечной точки чата
error-chat-protocol-io = сбой ввода-вывода чата
error-chat-protocol-json = сообщение чата не является корректным JSON для этого протокола
error-chat-protocol-no-modes = у сессии нет режимов
error-chat-protocol-not-text = у записи { $id } нет текста для добавления
error-chat-protocol-pull-request = не запрос на вытягивание GitHub, либо действие указано дважды
error-chat-protocol-pull-request-limit = уже сохранено { $count } запросов на вытягивание
error-chat-protocol-rail = неверная панель правой боковой панели
error-chat-protocol-rail-panel-limit = уже сохранено { $count } панелей правой боковой панели
error-chat-protocol-question-answers-limit = ответы на вопрос в записи { $id } превышают их количество или предел текста
error-chat-protocol-restore = запись восстановления чата не могла быть использована
error-chat-protocol-settings-limit = настройки чата размером { $bytes } байт превышают предел
error-chat-protocol-thread = поток чата не мог быть использован
error-chat-protocol-unknown-entry = нет записи { $id }
error-chat-protocol-unknown-permission = нет ожидающего запроса разрешения { $id }

error-chat-protocol-rail-tab = Вкладка правой панели недействительна или уже открыто { $count } вкладок
